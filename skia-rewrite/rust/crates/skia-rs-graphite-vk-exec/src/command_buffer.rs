//! Pure safe Rust port of `src/gpu/graphite/vk/VulkanCommandBuffer.cpp`.

use crate::graphics_pipeline::{COMBINED_UNIFORM_INDEX, STORAGE_BUFFER_INDEX};
use crate::vk_constants::*;

// ============================================================================
// Command pool flags & GPU stats math
// ============================================================================

/// Computes `VkCommandPoolCreateFlags` for `VulkanCommandBuffer::Make`.
#[inline]
pub const fn command_pool_create_flags(is_protected: bool) -> u32 {
    if is_protected {
        VK_COMMAND_POOL_CREATE_TRANSIENT_BIT | VK_COMMAND_POOL_CREATE_PROTECTED_BIT
    } else {
        VK_COMMAND_POOL_CREATE_TRANSIENT_BIT
    }
}

/// Exact port of `VulkanCommandBuffer::gpuStats` timestamp elapsed-nanoseconds calculation.
///
/// Matches C++:
/// ```cpp
/// uint64_t mask = validBits == 64 ? ~0ULL : (1ULL << validBits) - 1;
/// uint64_t elapsedTicks = (timestamps[1] - timestamps[0]) & mask;
/// uint64_t elapsedNanos = elapsedTicks * timestampPeriod;
/// ```
#[inline]
pub fn compute_elapsed_nanos(
    start_timestamp: u64,
    end_timestamp: u64,
    valid_bits: u32,
    timestamp_period: f32,
) -> u64 {
    let mask = if valid_bits >= 64 {
        u64::MAX
    } else {
        (1u64 << valid_bits).wrapping_sub(1)
    };
    let elapsed_ticks = end_timestamp.wrapping_sub(start_timestamp) & mask;
    ((elapsed_ticks as f32) * timestamp_period) as u64
}

// ============================================================================
// Image state update planning (`get_state_update_info`)
// ============================================================================

#[inline]
pub const fn is_special_queue_family(queue_family_index: u32) -> bool {
    queue_family_index == VK_QUEUE_FAMILY_EXTERNAL
        || queue_family_index == VK_QUEUE_FAMILY_FOREIGN_EXT
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ImageStateUpdateDecision {
    /// Illegal transition (e.g., special queue -> special queue).
    Invalid,
    /// Transition to an external/foreign queue: dstAccess = 0, dstStage = BOTTOM_OF_PIPE.
    ToSpecialQueue {
        new_layout: u32,
        new_queue_family_index: u32,
    },
    /// Normal transition: caller resolves dstAccess and dstStage from `new_layout`.
    Normal {
        new_layout: u32,
        new_queue_family_index: u32,
    },
}

/// Exact port of `get_state_update_info` decision logic.
#[inline]
pub const fn decide_image_state_update(
    current_layout: u32,
    current_queue_family_index: u32,
    requested_new_layout: u32,
    requested_new_queue_family_index: u32,
) -> ImageStateUpdateDecision {
    let new_layout = if requested_new_layout == VK_IMAGE_LAYOUT_UNDEFINED {
        current_layout
    } else {
        requested_new_layout
    };

    if is_special_queue_family(current_queue_family_index)
        && is_special_queue_family(requested_new_queue_family_index)
    {
        return ImageStateUpdateDecision::Invalid;
    }

    if is_special_queue_family(requested_new_queue_family_index) {
        return ImageStateUpdateDecision::ToSpecialQueue {
            new_layout,
            new_queue_family_index: requested_new_queue_family_index,
        };
    }

    ImageStateUpdateDecision::Normal {
        new_layout,
        new_queue_family_index: requested_new_queue_family_index,
    }
}

// ============================================================================
// Fence & queue submit error classification
// ============================================================================

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FenceStatus {
    Finished = 0,
    NotReady = 1,
    Error = 2,
}

/// Exact port of `VulkanCommandBuffer::isFinished` `vkGetFenceStatus` result handling.
#[inline]
pub const fn classify_fence_status(vk_result: i32) -> FenceStatus {
    match vk_result {
        VK_SUCCESS | VK_ERROR_DEVICE_LOST => FenceStatus::Finished,
        VK_NOT_READY => FenceStatus::NotReady,
        _ => FenceStatus::Error,
    }
}

/// Exact port of `VulkanCommandBuffer::submit` wait-stage mask per wait semaphore.
pub const WAIT_SEMAPHORE_STAGE_MASK: u32 =
    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SubmitFailureAction {
    pub wait_queue_idle: bool,
    pub sleep_1ms: bool,
    pub destroy_fence: bool,
}

/// Exact port of `VulkanCommandBuffer::submit` failure recovery decision.
#[inline]
pub const fn classify_submit_failure(
    vk_result: i32,
    sleep_after_lost_device_wait: bool,
) -> SubmitFailureAction {
    let is_device_lost = vk_result == VK_ERROR_DEVICE_LOST;
    SubmitFailureAction {
        wait_queue_idle: is_device_lost,
        sleep_1ms: is_device_lost && sleep_after_lost_device_wait,
        destroy_fence: true,
    }
}

/// Exact port of `VulkanCommandBuffer::waitUntilFinished` retry & post-wait sleep decisions.
#[inline]
pub const fn should_retry_fence_wait(vk_result: i32) -> bool {
    vk_result == VK_TIMEOUT
}

#[inline]
pub const fn should_sleep_after_fence_wait(
    vk_result: i32,
    sleep_after_lost_device_wait: bool,
) -> bool {
    vk_result == VK_ERROR_DEVICE_LOST && sleep_after_lost_device_wait
}

// ============================================================================
// Render pass texture layout transitions & render area alignment
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ImageLayoutTransition {
    pub layout: u32,
    pub access_mask: u32,
    pub stage_flags: u32,
}

/// Exact port of `assign_color_texture_layout`.
#[inline]
pub const fn color_texture_layout_transition(rp_reads_dst_as_input: bool) -> ImageLayoutTransition {
    let mut access = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    let mut stage = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    if rp_reads_dst_as_input {
        stage |= VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
        access |= VK_ACCESS_INPUT_ATTACHMENT_READ_BIT;
    }
    ImageLayoutTransition {
        layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        access_mask: access,
        stage_flags: stage,
    }
}

/// Exact port of `assign_resolve_texture_layout`.
#[inline]
pub const fn resolve_texture_layout_transition(
    load_msaa_from_resolve: bool,
) -> ImageLayoutTransition {
    let mut stage = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    let mut access = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT;
    if load_msaa_from_resolve {
        access |= VK_ACCESS_INPUT_ATTACHMENT_READ_BIT;
        stage |= VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
    } else {
        access |= VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    }
    ImageLayoutTransition {
        layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        access_mask: access,
        stage_flags: stage,
    }
}

/// Exact port of `setup_texture_layouts` depth-stencil layout transition.
#[inline]
pub const fn depth_stencil_texture_layout_transition() -> ImageLayoutTransition {
    ImageLayoutTransition {
        layout: VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
        access_mask: VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT
            | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
        stage_flags: VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT,
    }
}

/// Exact port of `get_render_area` in `VulkanCommandBuffer.cpp`.
///
/// Aligns `src_bounds` to `granularity` while clamping against `(max_width, max_height)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub const fn compute_render_area(
    src_bounds: IRect,
    granularity_width: u32,
    granularity_height: u32,
    max_width: i32,
    max_height: i32,
) -> IRect {
    let (left, right) = if granularity_width == 0 || granularity_width == 1 {
        (src_bounds.left, src_bounds.right)
    } else {
        let gw = granularity_width as i32;
        let mut right_adj = src_bounds.right % gw;
        if right_adj != 0 {
            right_adj = gw - right_adj;
        }
        let r = src_bounds.right + right_adj;
        if r > max_width {
            (0, max_width)
        } else {
            (src_bounds.left - (src_bounds.left % gw), r)
        }
    };

    let (top, bottom) = if granularity_height == 0 || granularity_height == 1 {
        (src_bounds.top, src_bounds.bottom)
    } else {
        let gh = granularity_height as i32;
        let mut bottom_adj = src_bounds.bottom % gh;
        if bottom_adj != 0 {
            bottom_adj = gh - bottom_adj;
        }
        let b = src_bounds.bottom + bottom_adj;
        if b > max_height {
            (0, max_height)
        } else {
            (src_bounds.top - (src_bounds.top % gh), b)
        }
    };

    IRect {
        left,
        top,
        right,
        bottom,
    }
}

// ============================================================================
// In-render-pass barriers, uniforms, copies, clear buffer, subresource overlap
// ============================================================================

/// Matches `skgpu::graphite::BarrierType` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BarrierType {
    None = 0,
    AdvancedNoncoherentBlend = 1,
    ReadDstFromInput = 2,
}

impl BarrierType {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::AdvancedNoncoherentBlend),
            2 => Some(Self::ReadDstFromInput),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawBarrierParams {
    pub src_stage_mask: u32,
    pub dst_stage_mask: u32,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
}

/// Exact port of `VulkanCommandBuffer::addBarrier`.
/// Returns `None` if no barrier is needed (coherent input attachment reads).
#[inline]
pub const fn draw_barrier_params(
    barrier_type: BarrierType,
    is_input_attachment_read_coherent: bool,
) -> Option<DrawBarrierParams> {
    match barrier_type {
        BarrierType::AdvancedNoncoherentBlend => Some(DrawBarrierParams {
            src_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            dst_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            src_access_mask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            dst_access_mask: VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT,
        }),
        BarrierType::ReadDstFromInput => {
            if is_input_attachment_read_coherent {
                None
            } else {
                Some(DrawBarrierParams {
                    src_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                    dst_stage_mask: VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                    src_access_mask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                    dst_access_mask: VK_ACCESS_INPUT_ATTACHMENT_READ_BIT,
                })
            }
        }
        BarrierType::None => None,
    }
}

/// Maps `UniformSlot` (`0 = kCombinedUniforms`, `1 = kStorage`) to buffer binding index.
#[inline]
pub const fn uniform_slot_to_buffer_index(slot: u32) -> Option<u32> {
    match slot {
        0 => Some(COMBINED_UNIFORM_INDEX),
        1 => Some(STORAGE_BUFFER_INDEX),
        _ => None,
    }
}

/// Exact port of `VulkanCommandBuffer::onCopyBufferToBuffer` post-copy destination buffer access
/// transition.
#[inline]
pub const fn post_copy_buffer_access(
    buffer_usage_flags: u32,
    used_for_cpu_read: bool,
) -> Option<(u32, u32)> {
    if (buffer_usage_flags & VK_BUFFER_USAGE_VERTEX_BUFFER_BIT) != 0 {
        Some((
            VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT,
            VK_PIPELINE_STAGE_VERTEX_INPUT_BIT,
        ))
    } else if (buffer_usage_flags & VK_BUFFER_USAGE_INDEX_BUFFER_BIT) != 0 {
        Some((
            VK_ACCESS_INDEX_READ_BIT,
            VK_PIPELINE_STAGE_VERTEX_INPUT_BIT,
        ))
    } else if used_for_cpu_read {
        Some((VK_ACCESS_HOST_READ_BIT, VK_PIPELINE_STAGE_HOST_BIT))
    } else {
        None
    }
}

/// Exact port of `bufferRowLength` computation in `onCopyTextureToBuffer` and `onCopyBufferToTexture`.
#[inline]
pub const fn compute_buffer_row_length(
    buffer_row_bytes: usize,
    bytes_per_block: usize,
    one_block_width: i32,
) -> u32 {
    if bytes_per_block == 0 {
        return 0;
    }
    ((buffer_row_bytes / bytes_per_block) * (one_block_width as usize)) as u32
}

/// Validates `VulkanCommandBuffer::pushConstants` invariants: size < 128 and 4-byte alignment.
#[inline]
pub const fn validate_push_constants(offset: u32, size: u32) -> bool {
    size < 128 && (offset & 0x3) == 0 && (size & 0x3) == 0
}

/// Exact port of mip-range overlap test in `VulkanCommandBuffer::pipelineBarrier`.
///
/// Returns `true` if two barriers on the same `VkImage` have overlapping mip level ranges
/// (requiring the existing barrier batch to be flushed first).
#[inline]
pub const fn image_barrier_mip_ranges_overlap(
    new_base_mip: u32,
    new_level_count: u32,
    old_base_mip: u32,
    old_level_count: u32,
) -> bool {
    if new_level_count == 0 || old_level_count == 0 {
        return false;
    }
    let new_start = new_base_mip;
    let new_end = new_base_mip.saturating_add(new_level_count).saturating_sub(1);
    let old_start = old_base_mip;
    let old_end = old_base_mip.saturating_add(old_level_count).saturating_sub(1);
    let max_start = if new_start > old_start {
        new_start
    } else {
        old_start
    };
    let min_end = if new_end < old_end { new_end } else { old_end };
    max_start <= min_end
}

/// Checks whether a blend constant update should emit `vkCmdSetBlendConstants` (compares against
/// cached constant).
#[inline]
pub fn blend_constants_changed(cached: [f32; 4], next: [f32; 4]) -> bool {
    cached != next
}

/// Decision for `VulkanCommandBuffer::onClearBuffer`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClearBufferDecision {
    NoOp = 0,
    Execute = 1,
    Invalid = 2,
}

#[inline]
pub const fn decide_clear_buffer(
    offset: usize,
    size: usize,
    buffer_size: usize,
    usage_flags: u32,
) -> ClearBufferDecision {
    if size == 0 {
        return ClearBufferDecision::NoOp;
    }
    if (offset & 3) != 0
        || (size & 3) != 0
        || (usage_flags & VK_BUFFER_USAGE_TRANSFER_DST_BIT) == 0
        || offset.saturating_add(size) > buffer_size
    {
        return ClearBufferDecision::Invalid;
    }
    ClearBufferDecision::Execute
}

/// Storage fallback texture stage flags calculation in `VulkanCommandBuffer::onAddRenderPass`.
#[inline]
pub const fn resolve_storage_fallback_stage_flags(vk_stage_flags: u32) -> u32 {
    if vk_stage_flags != 0 {
        vk_stage_flags
    } else {
        VK_PIPELINE_STAGE_VERTEX_SHADER_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT
    }
}

/// Descriptor layout & access flags for a compute dispatch texture binding in
/// `VulkanCommandBuffer::bindDispatchResources`.
#[inline]
pub const fn compute_dispatch_texture_transition(vk_descriptor_type: u32) -> ImageLayoutTransition {
    if vk_descriptor_type == VK_DESCRIPTOR_TYPE_STORAGE_IMAGE {
        ImageLayoutTransition {
            layout: VK_IMAGE_LAYOUT_GENERAL,
            access_mask: VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT,
            stage_flags: VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
        }
    } else {
        ImageLayoutTransition {
            layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            access_mask: VK_ACCESS_SHADER_READ_BIT,
            stage_flags: VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_elapsed_nanos_wrap_and_mask() {
        // 36-bit counter wrap
        let valid_bits = 36;
        let max_val = (1u64 << valid_bits) - 1;
        let start = max_val - 9;
        let end = 10; // delta = 20 ticks
        assert_eq!(compute_elapsed_nanos(start, end, valid_bits, 1.0), 20);
        assert_eq!(compute_elapsed_nanos(100, 350, 64, 2.5), 625);
    }

    #[test]
    fn test_decide_image_state_update() {
        // Special -> special is illegal
        assert_eq!(
            decide_image_state_update(
                VK_IMAGE_LAYOUT_GENERAL,
                VK_QUEUE_FAMILY_EXTERNAL,
                VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                VK_QUEUE_FAMILY_FOREIGN_EXT,
            ),
            ImageStateUpdateDecision::Invalid
        );

        // Undefined new layout preserves current layout
        assert_eq!(
            decide_image_state_update(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                0,
                VK_IMAGE_LAYOUT_UNDEFINED,
                VK_QUEUE_FAMILY_EXTERNAL,
            ),
            ImageStateUpdateDecision::ToSpecialQueue {
                new_layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                new_queue_family_index: VK_QUEUE_FAMILY_EXTERNAL,
            }
        );

        // Normal transition
        assert_eq!(
            decide_image_state_update(
                VK_IMAGE_LAYOUT_UNDEFINED,
                0,
                VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                VK_QUEUE_FAMILY_IGNORED,
            ),
            ImageStateUpdateDecision::Normal {
                new_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                new_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            }
        );
    }

    #[test]
    fn test_compute_render_area_granularity_and_clamping() {
        let src = IRect {
            left: 10,
            top: 15,
            right: 50,
            bottom: 70,
        };
        // Unit granularity -> unchanged
        assert_eq!(compute_render_area(src, 1, 1, 100, 100), src);
        // 16x16 granularity within bounds -> left=0, right=64, top=0, bottom=80
        assert_eq!(
            compute_render_area(src, 16, 16, 100, 100),
            IRect {
                left: 0,
                top: 0,
                right: 64,
                bottom: 80,
            }
        );
        // Right/bottom exceeds max -> clamped to full [0..max]
        assert_eq!(
            compute_render_area(src, 16, 16, 60, 75),
            IRect {
                left: 0,
                top: 0,
                right: 60,
                bottom: 75,
            }
        );
    }

    #[test]
    fn test_image_barrier_mip_overlap() {
        assert!(image_barrier_mip_ranges_overlap(0, 3, 2, 2));
        assert!(!image_barrier_mip_ranges_overlap(0, 2, 2, 2));
        assert!(image_barrier_mip_ranges_overlap(3, 1, 0, 5));
        assert!(!image_barrier_mip_ranges_overlap(0, 0, 0, 1));
    }

    #[test]
    fn test_draw_barrier_params() {
        assert!(draw_barrier_params(BarrierType::ReadDstFromInput, true).is_none());
        let p = draw_barrier_params(BarrierType::ReadDstFromInput, false).unwrap();
        assert_eq!(p.dst_stage_mask, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT);
        assert_eq!(p.dst_access_mask, VK_ACCESS_INPUT_ATTACHMENT_READ_BIT);

        let adv = draw_barrier_params(BarrierType::AdvancedNoncoherentBlend, true).unwrap();
        assert_eq!(
            adv.dst_access_mask,
            VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT
        );
    }

    #[test]
    fn test_post_copy_buffer_access() {
        assert_eq!(
            post_copy_buffer_access(VK_BUFFER_USAGE_VERTEX_BUFFER_BIT, false),
            Some((
                VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT,
                VK_PIPELINE_STAGE_VERTEX_INPUT_BIT
            ))
        );
        assert_eq!(
            post_copy_buffer_access(VK_BUFFER_USAGE_INDEX_BUFFER_BIT, false),
            Some((VK_ACCESS_INDEX_READ_BIT, VK_PIPELINE_STAGE_VERTEX_INPUT_BIT))
        );
        assert_eq!(
            post_copy_buffer_access(0, true),
            Some((VK_ACCESS_HOST_READ_BIT, VK_PIPELINE_STAGE_HOST_BIT))
        );
        assert_eq!(post_copy_buffer_access(0, false), None);
    }

    #[test]
    fn test_clear_buffer_decision() {
        assert_eq!(
            decide_clear_buffer(0, 0, 64, VK_BUFFER_USAGE_TRANSFER_DST_BIT),
            ClearBufferDecision::NoOp
        );
        assert_eq!(
            decide_clear_buffer(4, 16, 64, VK_BUFFER_USAGE_TRANSFER_DST_BIT),
            ClearBufferDecision::Execute
        );
        assert_eq!(
            decide_clear_buffer(2, 16, 64, VK_BUFFER_USAGE_TRANSFER_DST_BIT),
            ClearBufferDecision::Invalid
        );
        assert_eq!(
            decide_clear_buffer(60, 8, 64, VK_BUFFER_USAGE_TRANSFER_DST_BIT),
            ClearBufferDecision::Invalid
        );
    }
}
