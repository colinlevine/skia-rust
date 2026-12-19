//! Safe Rust port of `GrVkCommandBuffer.cpp` and `GrVkCommandPool.cpp`.
//!
//! Covers command-buffer cached dynamic/binding state, barrier coalescing and overlap detection,
//! queue submission planning, fence status classification, buffer copy/update validation, and
//! command pool creation/recycling policies.

use crate::vk_constants::*;

/// Maximum number of vertex/instance input buffer bindings cached per command buffer.
pub const MAX_INPUT_BUFFERS: usize = 2;

/// Maximum inline byte size allowed by Vulkan's `vkCmdUpdateBuffer`.
pub const MAX_CMD_UPDATE_BUFFER_BYTES: u64 = 65_536;

/// Wait stage mask used when waiting on client-provided semaphores during queue submission.
pub const WAIT_SEMAPHORE_STAGE_MASK: u32 =
    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT;

/// Cached dynamic and binding state for a `GrVkCommandBuffer`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CmdBufferCachedState {
    pub bound_input_buffers: [u64; MAX_INPUT_BUFFERS],
    pub bound_index_buffer: u64,
    pub cached_viewport: VkViewportData,
    pub cached_scissor: VkRect2DData,
    pub cached_blend_constant: [f32; 4],
}

impl Default for CmdBufferCachedState {
    fn default() -> Self {
        Self::invalidated()
    }
}

impl CmdBufferCachedState {
    /// Returns the invalidated sentinel state matching `GrVkCommandBuffer::invalidateState()`.
    #[inline]
    pub const fn invalidated() -> Self {
        Self {
            bound_input_buffers: [0; MAX_INPUT_BUFFERS],
            bound_index_buffer: 0,
            cached_viewport: VkViewportData {
                x: 0.0,
                y: 0.0,
                width: -1.0, // Viewport must have a width greater than 0
                height: 0.0,
                min_depth: 0.0,
                max_depth: 0.0,
            },
            cached_scissor: VkRect2DData {
                offset_x: -1, // Scissor offset must be >= 0 to be valid
                offset_y: 0,
                extent_width: 0,
                extent_height: 0,
            },
            cached_blend_constant: [-1.0; 4],
        }
    }

    #[inline]
    pub fn invalidate(&mut self) {
        *self = Self::invalidated();
    }

    /// Checks whether binding `vk_buffer` at `binding` changes cached state.
    /// Updates the cache and returns `true` if `vkCmdBindVertexBuffers` must be issued.
    #[inline]
    pub fn bind_input_buffer(&mut self, binding: usize, vk_buffer: u64) -> bool {
        if binding >= MAX_INPUT_BUFFERS {
            return false;
        }
        if self.bound_input_buffers[binding] != vk_buffer {
            self.bound_input_buffers[binding] = vk_buffer;
            true
        } else {
            false
        }
    }

    /// Checks whether binding `vk_buffer` as index buffer changes cached state.
    /// Updates the cache and returns `true` if `vkCmdBindIndexBuffer` must be issued.
    #[inline]
    pub fn bind_index_buffer(&mut self, vk_buffer: u64) -> bool {
        if self.bound_index_buffer != vk_buffer {
            self.bound_index_buffer = vk_buffer;
            true
        } else {
            false
        }
    }

    /// Bitwise viewport comparison matching C++ `memcmp(viewports, &fCachedViewport, sizeof)`.
    #[inline]
    pub fn set_viewport(&mut self, vp: VkViewportData) -> bool {
        if !viewport_bits_eq(&self.cached_viewport, &vp) {
            self.cached_viewport = vp;
            true
        } else {
            false
        }
    }

    /// Bitwise scissor comparison matching C++ `memcmp(scissors, &fCachedScissor, sizeof)`.
    #[inline]
    pub fn set_scissor(&mut self, scissor: VkRect2DData) -> bool {
        if self.cached_scissor != scissor {
            self.cached_scissor = scissor;
            true
        } else {
            false
        }
    }

    /// Bitwise blend-constant comparison matching C++ `memcmp(blendConstants, fCachedBlendConstant, 16)`.
    #[inline]
    pub fn set_blend_constants(&mut self, constants: [f32; 4]) -> bool {
        if !f32x4_bits_eq(&self.cached_blend_constant, &constants) {
            self.cached_blend_constant = constants;
            true
        } else {
            false
        }
    }
}

#[inline]
pub fn viewport_bits_eq(a: &VkViewportData, b: &VkViewportData) -> bool {
    a.x.to_bits() == b.x.to_bits()
        && a.y.to_bits() == b.y.to_bits()
        && a.width.to_bits() == b.width.to_bits()
        && a.height.to_bits() == b.height.to_bits()
        && a.min_depth.to_bits() == b.min_depth.to_bits()
        && a.max_depth.to_bits() == b.max_depth.to_bits()
}

#[inline]
pub fn f32x4_bits_eq(a: &[f32; 4], b: &[f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

/// Summary of an existing queued image barrier for mip-range overlap detection.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueuedImageBarrierRange {
    pub image: u64,
    pub aspect_mask: u32,
    pub base_mip_level: u32,
    pub level_count: u32,
    pub base_array_layer: u32,
    pub layer_count: u32,
}

/// Checks if a barrier is valid inside an active render pass (subpass self-dependency).
#[inline]
pub const fn is_valid_subpass_barrier(
    is_image_barrier: bool,
    old_layout: u32,
    new_layout: u32,
    src_queue_family: u32,
    dst_queue_family: u32,
    by_region: bool,
) -> bool {
    is_image_barrier
        && old_layout == new_layout
        && src_queue_family == VK_QUEUE_FAMILY_IGNORED
        && dst_queue_family == VK_QUEUE_FAMILY_IGNORED
        && by_region
}

/// Returns `true` if two image barriers on the same `VkImage` overlap in mip level range
/// (`max(a_start, b_start) <= min(a_end, b_end)`).
#[inline]
pub const fn image_barriers_overlap(
    a_image: u64,
    a_base_mip: u32,
    a_level_count: u32,
    b_image: u64,
    b_base_mip: u32,
    b_level_count: u32,
) -> bool {
    if a_image != b_image || a_level_count == 0 || b_level_count == 0 {
        return false;
    }
    let a_end = a_base_mip + a_level_count - 1;
    let b_end = b_base_mip + b_level_count - 1;
    let max_start = if a_base_mip > b_base_mip {
        a_base_mip
    } else {
        b_base_mip
    };
    let min_end = if a_end < b_end { a_end } else { b_end };
    max_start <= min_end
}

/// Zero-allocation iterator version of [`image_barrier_overlaps_batch`].
#[inline]
pub fn image_barrier_overlaps_iter<I>(
    existing: I,
    candidate: &QueuedImageBarrierRange,
) -> bool
where
    I: IntoIterator<Item = QueuedImageBarrierRange>,
{
    if candidate.level_count == 0 {
        return false;
    }
    for cur in existing {
        if image_barriers_overlap(
            cur.image,
            cur.base_mip_level,
            cur.level_count,
            candidate.image,
            candidate.base_mip_level,
            candidate.level_count,
        ) {
            return true;
        }
    }
    false
}

/// Returns `true` if `candidate` overlaps any queued image barrier on the same `VkImage`
/// in mip level range (`max(newStart, oldStart) <= min(newEnd, oldEnd)`).
///
/// Matches `GrVkCommandBuffer::pipelineBarrier()`.
pub fn image_barrier_overlaps_batch(
    existing: &[QueuedImageBarrierRange],
    candidate: &QueuedImageBarrierRange,
) -> bool {
    image_barrier_overlaps_iter(existing.iter().copied(), candidate)
}

/// Computes `VkDependencyFlags` from the accumulated `by_region` flag.
#[inline]
pub const fn barrier_dependency_flags(barriers_by_region: bool) -> u32 {
    if barriers_by_region {
        VK_DEPENDENCY_BY_REGION_BIT
    } else {
        0
    }
}

/// Pure safe Rust state tracker for coalesced pipeline barriers.
#[derive(Debug, Default, Clone)]
pub struct BarrierBatchTracker {
    pub buffer_barrier_count: usize,
    pub image_barriers: Vec<QueuedImageBarrierRange>,
    pub barriers_by_region: bool,
    pub src_stage_mask: u32,
    pub dst_stage_mask: u32,
}

impl BarrierBatchTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Plans adding a buffer barrier; returns `true` if barriers should be flushed immediately
    /// after adding (i.e. inside an active render pass).
    pub fn record_buffer_barrier(
        &mut self,
        src_stage_mask: u32,
        dst_stage_mask: u32,
        by_region: bool,
        in_render_pass: bool,
    ) -> bool {
        self.buffer_barrier_count += 1;
        self.barriers_by_region |= by_region;
        self.src_stage_mask |= src_stage_mask;
        self.dst_stage_mask |= dst_stage_mask;
        in_render_pass
    }

    /// Plans adding an image barrier. Returns `(flush_before_push, flush_after_push)`.
    pub fn record_image_barrier(
        &mut self,
        range: QueuedImageBarrierRange,
        src_stage_mask: u32,
        dst_stage_mask: u32,
        by_region: bool,
        in_render_pass: bool,
    ) -> (bool, bool) {
        let flush_before = image_barrier_overlaps_batch(&self.image_barriers, &range);
        if flush_before {
            self.clear();
        }
        self.image_barriers.push(range);
        self.barriers_by_region |= by_region;
        self.src_stage_mask |= src_stage_mask;
        self.dst_stage_mask |= dst_stage_mask;
        (flush_before, in_render_pass)
    }

    #[inline]
    pub fn has_pending(&self) -> bool {
        self.buffer_barrier_count > 0 || !self.image_barriers.is_empty()
    }

    #[inline]
    pub fn dependency_flags(&self) -> u32 {
        barrier_dependency_flags(self.barriers_by_region)
    }

    pub fn clear(&mut self) {
        self.buffer_barrier_count = 0;
        self.image_barriers.clear();
        self.barriers_by_region = false;
        self.src_stage_mask = 0;
        self.dst_stage_mask = 0;
    }
}

/// Classification of `vkGetFenceStatus` result.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FenceStatus {
    Finished = 0,
    NotReady = 1,
    Invalid = 2,
}

/// Classifies the `VkResult` returned by `vkGetFenceStatus`.
/// Matches `GrVkPrimaryCommandBuffer::finished()`.
#[inline]
pub const fn classify_fence_status(vk_result: i32) -> FenceStatus {
    match vk_result {
        VK_SUCCESS | VK_ERROR_DEVICE_LOST => FenceStatus::Finished,
        VK_NOT_READY => FenceStatus::NotReady,
        _ => FenceStatus::Invalid,
    }
}

/// Returns `true` if `vkWaitForFences` should be retried (work around spurious `VK_TIMEOUT`).
#[inline]
pub const fn should_retry_wait_for_fences(vk_result: i32) -> bool {
    vk_result == VK_TIMEOUT
}

/// Queue submission post-error action plan.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubmitErrorPlan {
    pub succeeded: bool,
    pub wait_queue_idle: bool,
    pub sleep_after_wait: bool,
    pub destroy_fence: bool,
}

/// Computes recovery actions after `vkQueueSubmit` returns `submit_result`.
#[inline]
pub const fn plan_submit_result(
    submit_result: i32,
    sleep_after_lost_device_wait: bool,
) -> SubmitErrorPlan {
    if submit_result == VK_SUCCESS {
        SubmitErrorPlan {
            succeeded: true,
            wait_queue_idle: false,
            sleep_after_wait: false,
            destroy_fence: false,
        }
    } else if submit_result == VK_ERROR_DEVICE_LOST {
        SubmitErrorPlan {
            succeeded: false,
            wait_queue_idle: true,
            sleep_after_wait: sleep_after_lost_device_wait,
            destroy_fence: true,
        }
    } else {
        SubmitErrorPlan {
            succeeded: false,
            wait_queue_idle: false,
            sleep_after_wait: false,
            destroy_fence: true,
        }
    }
}

/// Computes the `VkSubmitInfo` extension chain flags.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueueSubmitPNextPlan {
    pub use_protected_submit: bool,
    pub use_frame_boundary: bool,
    pub frame_boundary_flags: u32,
    pub wait_stage_mask: u32,
}

#[inline]
pub const fn plan_queue_submit_pnext(
    is_protected: bool,
    mark_frame_boundary: bool,
    supports_frame_boundary: bool,
) -> QueueSubmitPNextPlan {
    let use_frame_boundary = mark_frame_boundary && supports_frame_boundary;
    QueueSubmitPNextPlan {
        use_protected_submit: is_protected,
        use_frame_boundary,
        frame_boundary_flags: if use_frame_boundary {
            VK_FRAME_BOUNDARY_FRAME_END_BIT_EXT
        } else {
            0
        },
        wait_stage_mask: WAIT_SEMAPHORE_STAGE_MASK,
    }
}

/// Computes `VkCommandPoolCreateFlags` for `GrVkCommandPool::Create()`.
#[inline]
pub const fn command_pool_create_flags(is_protected: bool) -> u32 {
    if is_protected {
        VK_COMMAND_POOL_CREATE_TRANSIENT_BIT | VK_COMMAND_POOL_CREATE_PROTECTED_BIT
    } else {
        VK_COMMAND_POOL_CREATE_TRANSIENT_BIT
    }
}

/// Returns `true` if a recycled secondary command buffer should be kept in the pool's cache,
/// or `false` if it should be freed immediately (`vkFreeCommandBuffers`).
#[inline]
pub const fn should_cache_recycled_secondary_cb(
    current_cached: usize,
    max_cached: usize,
) -> bool {
    current_cached < max_cached
}

/// Computes `VkSubpassContents` from `for_secondary_cb`.
#[inline]
pub const fn subpass_contents(for_secondary_cb: bool) -> u32 {
    if for_secondary_cb {
        VK_SUBPASS_CONTENTS_SECONDARY_COMMAND_BUFFERS
    } else {
        VK_SUBPASS_CONTENTS_INLINE
    }
}

/// Returns the begin usage flags for primary and secondary command buffers.
#[inline]
pub const fn primary_cb_begin_usage_flags() -> u32 {
    VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT
}

#[inline]
pub const fn secondary_cb_begin_usage_flags() -> u32 {
    VK_COMMAND_BUFFER_USAGE_RENDER_PASS_CONTINUE_BIT | VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT
}

/// Converts an `IRect` render pass bounds into a `VkRect2DData`.
#[inline]
pub const fn render_pass_begin_area(bounds: IRect) -> VkRect2DData {
    VkRect2DData {
        offset_x: bounds.left,
        offset_y: bounds.top,
        extent_width: bounds.width() as u32,
        extent_height: bounds.height() as u32,
    }
}

/// Validates parameters for `GrVkCommandBuffer::pushConstants()`.
#[inline]
pub const fn validate_push_constants_params(offset: u32, size: u32) -> bool {
    (offset & 0x3) == 0 && (size & 0x3) == 0
}

/// Validates parameters for `GrVkPrimaryCommandBuffer::updateBuffer()`.
#[inline]
pub const fn validate_update_buffer_params(dst_offset: u64, data_size: u64) -> bool {
    (dst_offset & 0x3) == 0 && (data_size & 0x3) == 0 && data_size <= MAX_CMD_UPDATE_BUFFER_BYTES
}

/// Validates a `VkBufferCopy` region against `src_size` and `dst_size`.
#[inline]
pub const fn validate_buffer_copy_region(
    src_offset: u64,
    dst_offset: u64,
    size: u64,
    src_size: u64,
    dst_size: u64,
) -> bool {
    if size == 0 || src_offset >= src_size || dst_offset >= dst_size {
        return false;
    }
    match (src_offset.checked_add(size), dst_offset.checked_add(size)) {
        (Some(src_end), Some(dst_end)) => src_end <= src_size && dst_end <= dst_size,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_state_invalidation_and_dedup() {
        let mut s = CmdBufferCachedState::invalidated();
        assert_eq!(s.cached_viewport.width, -1.0);
        assert_eq!(s.cached_scissor.offset_x, -1);
        assert_eq!(s.cached_blend_constant, [-1.0; 4]);

        assert!(s.bind_input_buffer(0, 100));
        assert!(!s.bind_input_buffer(0, 100));
        assert!(s.bind_input_buffer(0, 200));
        assert!(s.bind_input_buffer(1, 300));
        assert!(!s.bind_input_buffer(2, 400));

        assert!(s.bind_index_buffer(99));
        assert!(!s.bind_index_buffer(99));

        let vp = VkViewportData {
            x: 0.0,
            y: 0.0,
            width: 128.0,
            height: 64.0,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        assert!(s.set_viewport(vp));
        assert!(!s.set_viewport(vp));

        let sc = VkRect2DData {
            offset_x: 0,
            offset_y: 0,
            extent_width: 128,
            extent_height: 64,
        };
        assert!(s.set_scissor(sc));
        assert!(!s.set_scissor(sc));

        assert!(s.set_blend_constants([0.25, 0.5, 0.75, 1.0]));
        assert!(!s.set_blend_constants([0.25, 0.5, 0.75, 1.0]));
        // Distinguish -0.0 from +0.0 just like memcmp
        assert!(s.set_blend_constants([0.0, 0.0, 0.0, 0.0]));
        assert!(s.set_blend_constants([-0.0, 0.0, 0.0, 0.0]));

        s.invalidate();
        assert!(s.bind_input_buffer(0, 200));
        assert!(s.set_viewport(vp));
    }

    #[test]
    fn barrier_overlap_and_batching() {
        let mut tracker = BarrierBatchTracker::new();
        let r1 = QueuedImageBarrierRange {
            image: 42,
            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
            base_mip_level: 0,
            level_count: 2, // [0, 1]
            base_array_layer: 0,
            layer_count: 1,
        };
        assert_eq!(
            tracker.record_image_barrier(r1, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, false, false),
            (false, false)
        );
        // Non-overlapping mip [2, 3] on same image: no flush
        let r2 = QueuedImageBarrierRange {
            base_mip_level: 2,
            level_count: 2,
            ..r1
        };
        assert_eq!(
            tracker.record_image_barrier(r2, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, true, false),
            (false, false)
        );
        assert_eq!(tracker.dependency_flags(), VK_DEPENDENCY_BY_REGION_BIT);

        // Overlapping mip [1, 2] on same image: must flush first!
        let r3 = QueuedImageBarrierRange {
            base_mip_level: 1,
            level_count: 2,
            ..r1
        };
        assert_eq!(
            tracker.record_image_barrier(r3, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, false, false),
            (true, false)
        );
        assert_eq!(tracker.image_barriers.len(), 1);
        assert_eq!(tracker.dependency_flags(), 0);
    }

    #[test]
    fn subpass_barrier_and_fence_and_pool() {
        assert!(is_valid_subpass_barrier(
            true,
            VK_IMAGE_LAYOUT_GENERAL,
            VK_IMAGE_LAYOUT_GENERAL,
            VK_QUEUE_FAMILY_IGNORED,
            VK_QUEUE_FAMILY_IGNORED,
            true
        ));
        assert!(!is_valid_subpass_barrier(
            false,
            VK_IMAGE_LAYOUT_GENERAL,
            VK_IMAGE_LAYOUT_GENERAL,
            VK_QUEUE_FAMILY_IGNORED,
            VK_QUEUE_FAMILY_IGNORED,
            true
        ));
        assert!(!is_valid_subpass_barrier(
            true,
            VK_IMAGE_LAYOUT_GENERAL,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            VK_QUEUE_FAMILY_IGNORED,
            VK_QUEUE_FAMILY_IGNORED,
            true
        ));

        assert_eq!(classify_fence_status(VK_SUCCESS), FenceStatus::Finished);
        assert_eq!(classify_fence_status(VK_ERROR_DEVICE_LOST), FenceStatus::Finished);
        assert_eq!(classify_fence_status(VK_NOT_READY), FenceStatus::NotReady);
        assert_eq!(classify_fence_status(VK_ERROR_OUT_OF_HOST_MEMORY), FenceStatus::Invalid);
        assert!(should_retry_wait_for_fences(VK_TIMEOUT));
        assert!(!should_retry_wait_for_fences(VK_SUCCESS));

        assert_eq!(
            command_pool_create_flags(false),
            VK_COMMAND_POOL_CREATE_TRANSIENT_BIT
        );
        assert_eq!(
            command_pool_create_flags(true),
            VK_COMMAND_POOL_CREATE_TRANSIENT_BIT | VK_COMMAND_POOL_CREATE_PROTECTED_BIT
        );
        assert!(should_cache_recycled_secondary_cb(3, 4));
        assert!(!should_cache_recycled_secondary_cb(4, 4));

        assert!(validate_update_buffer_params(0, 65536));
        assert!(!validate_update_buffer_params(2, 16));
        assert!(!validate_update_buffer_params(0, 65540));
        assert!(validate_buffer_copy_region(16, 32, 64, 80, 128));
        assert!(!validate_buffer_copy_region(16, 32, 65, 80, 128));
    }

    #[test]
    fn image_barrier_overlap_zero_alloc_iter() {
        assert!(image_barriers_overlap(10, 0, 2, 10, 1, 2));
        assert!(!image_barriers_overlap(10, 0, 2, 10, 2, 2));
        assert!(!image_barriers_overlap(10, 0, 2, 11, 0, 2));
        assert!(!image_barriers_overlap(10, 0, 0, 10, 0, 2));

        let existing = [
            QueuedImageBarrierRange {
                image: 1,
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            },
            QueuedImageBarrierRange {
                image: 2,
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                base_mip_level: 2,
                level_count: 3,
                base_array_layer: 0,
                layer_count: 1,
            },
        ];
        let hit = QueuedImageBarrierRange {
            image: 2,
            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
            base_mip_level: 4,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        };
        let miss = QueuedImageBarrierRange {
            base_mip_level: 5,
            ..hit
        };
        assert!(image_barrier_overlaps_iter(existing.into_iter(), &hit));
        assert!(!image_barrier_overlaps_iter(existing.into_iter(), &miss));
    }
}
