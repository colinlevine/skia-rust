//! Safe Rust port of `GrVkGpu.cpp`, `GrVkContextThreadSafeProxy.cpp`, and
//! `GrVkDirectContext.cpp`.
//!
//! Covers context/characterization validation, render-pass self-dependency & discardable-MSAA
//! planning, `VkResult` error/device-lost/OOM classification, backend image/texture/RT
//! validation, backend surface creation descriptors, buffer transfer barriers, pixel transfer /
//! readback / linear & optimal upload region math, level-clear subresource merging, mipmap
//! generation steps, copy-surface strategy selection, xfer barriers, and mutable state
//! queue-family transition guards.

use crate::vk_constants::*;

/// Maximum texture memory size heuristic used in `GrVkGpu::isTestingOnlyBackendTexture()`.
pub const MAX_TESTING_ONLY_BACKEND_TEX_BYTES: u64 = 8192 * 8192;

// ============================================================================
// 1. GrVkContextThreadSafeProxy & GrVkDirectContext validation
// ============================================================================

/// Validates a `GrSurfaceCharacterization` for Vulkan.
/// Exact port of `GrVkContextThreadSafeProxy::isValidCharacterizationForVulkan()`.
#[inline]
pub const fn is_valid_characterization_for_vulkan(
    is_textureable: bool,
    is_mipmapped: bool,
    is_protected: bool,
    vk_rt_supports_input_attachment: bool,
    for_vulkan_secondary_cb: bool,
    caps_supports_protected_content: bool,
) -> bool {
    if for_vulkan_secondary_cb
        && (is_textureable || is_mipmapped || vk_rt_supports_input_attachment)
    {
        return false;
    }
    is_protected == caps_supports_protected_content
}

/// Validates required handles in `skgpu::VulkanBackendContext` before creating `GrVkGpu`.
#[inline]
pub const fn validate_vulkan_backend_handles(
    has_instance: bool,
    has_physical_device: bool,
    has_device: bool,
    has_queue: bool,
    has_get_proc: bool,
) -> bool {
    has_instance && has_physical_device && has_device && has_queue && has_get_proc
}

/// Validates protected-context compatibility with `GrVkCaps::supportsProtectedContent()`.
#[inline]
pub const fn validate_protected_context_support(
    is_protected_context: bool,
    caps_supports_protected_content: bool,
) -> bool {
    !is_protected_context || caps_supports_protected_content
}

// ============================================================================
// 2. Render Pass Self-Dependency, Discardable MSAA & Clear Values
// ============================================================================

/// Converts `GrXferBarrierFlags` into `GrVkRenderPass::SelfDependencyFlags`.
#[inline]
pub const fn xfer_barrier_flags_to_self_dep_flags(render_pass_xfer_barriers: u32) -> u32 {
    let mut self_dep = SELF_DEP_FLAG_NONE;
    if (render_pass_xfer_barriers & GR_XFER_BARRIER_FLAG_BLEND) != 0 {
        self_dep |= SELF_DEP_FLAG_FOR_NON_COHERENT_ADV_BLEND;
    }
    if (render_pass_xfer_barriers & GR_XFER_BARRIER_FLAG_TEXTURE) != 0 {
        self_dep |= SELF_DEP_FLAG_FOR_INPUT_ATTACHMENT;
    }
    self_dep
}

/// Planned render-pass resolve & load/store configuration for `GrVkGpu::onGetOpsRenderPass()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpsRenderPassSetupPlan {
    pub self_dep_flags: u32,
    pub with_resolve: bool,
    pub load_from_resolve: u32,
    pub local_color_load_op: u32,
    pub local_color_store_op: u32,
    pub resolve_load_op: u32,
    pub resolve_store_op: u32,
}

#[inline]
pub const fn plan_ops_render_pass_setup(
    render_pass_xfer_barriers: u32,
    use_msaa_surface: bool,
    rt_supports_discardable_msaa: bool,
    color_load_op: u32,
    color_store_op: u32,
) -> OpsRenderPassSetupPlan {
    let self_dep_flags = xfer_barrier_flags_to_self_dep_flags(render_pass_xfer_barriers);
    let mut local_color_load_op = color_load_op;
    let mut local_color_store_op = color_store_op;
    let mut with_resolve = false;
    let mut load_from_resolve = LOAD_FROM_RESOLVE_NO;
    let mut resolve_load_op = GR_LOAD_OP_LOAD;
    let resolve_store_op = GR_STORE_OP_STORE;

    if use_msaa_surface && rt_supports_discardable_msaa {
        with_resolve = true;
        local_color_store_op = GR_STORE_OP_DISCARD;
        if color_load_op == GR_LOAD_OP_LOAD {
            load_from_resolve = LOAD_FROM_RESOLVE_LOAD;
            local_color_load_op = GR_LOAD_OP_DISCARD;
        } else {
            resolve_load_op = GR_LOAD_OP_DISCARD;
        }
    }

    OpsRenderPassSetupPlan {
        self_dep_flags,
        with_resolve,
        load_from_resolve,
        local_color_load_op,
        local_color_store_op,
        resolve_load_op,
        resolve_store_op,
    }
}

/// Plans render pass flags for `GrVkGpu::compile()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompileRenderPassPlan {
    pub self_dep_flags: u32,
    pub load_from_resolve: u32,
}

#[inline]
pub const fn plan_compile_render_pass(
    render_pass_barriers: u32,
    program_will_use_discardable_msaa: bool,
    color_load_op: u32,
) -> CompileRenderPassPlan {
    let self_dep_flags = xfer_barrier_flags_to_self_dep_flags(render_pass_barriers);
    let load_from_resolve =
        if program_will_use_discardable_msaa && color_load_op == GR_LOAD_OP_LOAD {
            LOAD_FROM_RESOLVE_LOAD
        } else {
            LOAD_FROM_RESOLVE_NO
        };
    CompileRenderPassPlan {
        self_dep_flags,
        load_from_resolve,
    }
}

/// Computes the stencil clear index inside the 3-element `VkClearValue clears[3]` array
/// in `GrVkGpu::beginRenderPass()`.
#[inline]
pub const fn render_pass_stencil_clear_index(has_resolve_attachment: bool) -> usize {
    if has_resolve_attachment { 2 } else { 1 }
}

// ============================================================================
// 3. Submission, Sync & VkResult Classification
// ============================================================================

/// Returns `true` if `GrVkGpu::submitCommandBuffer()` can fast-path without submitting to VkQueue.
#[inline]
pub const fn should_skip_empty_queue_submit(
    cb_has_work: bool,
    sync_cpu: bool,
    signal_sem_count: usize,
    wait_sem_count: usize,
) -> bool {
    !cb_has_work && !sync_cpu && signal_sem_count == 0 && wait_sem_count == 0
}

/// Classification of `GrVkGpu::checkVkResult(VkResult)`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VkResultAction {
    Success = 0,
    DeviceLostInvokeCallback = 1,
    DeviceLostUnknownInvokeCallback = 2,
    DeviceLostAlready = 3,
    OutOfMemory = 4,
    OtherError = 5,
}

#[inline]
pub const fn classify_vk_result(vk_result: i32, already_device_lost: bool) -> VkResultAction {
    match vk_result {
        VK_SUCCESS => VkResultAction::Success,
        VK_ERROR_DEVICE_LOST => {
            if already_device_lost {
                VkResultAction::DeviceLostAlready
            } else {
                VkResultAction::DeviceLostInvokeCallback
            }
        }
        VK_ERROR_UNKNOWN => {
            if already_device_lost {
                VkResultAction::DeviceLostAlready
            } else {
                VkResultAction::DeviceLostUnknownInvokeCallback
            }
        }
        VK_ERROR_OUT_OF_DEVICE_MEMORY | VK_ERROR_OUT_OF_HOST_MEMORY => VkResultAction::OutOfMemory,
        _ => VkResultAction::OtherError,
    }
}

/// Returns `true` if `GrVkGpu::finishOutstandingGpuWork()` should sleep 1ms after queue wait.
#[inline]
pub const fn should_sleep_after_queue_wait(
    sleep_after_lost_device_wait: bool,
    wait_result: i32,
    is_device_lost: bool,
) -> bool {
    sleep_after_lost_device_wait && (wait_result == VK_ERROR_DEVICE_LOST || is_device_lost)
}

/// Validates `(GrGpuBufferType, GrAccessPattern)` combinations matching `GrVkGpu::onCreateBuffer()`.
#[inline]
pub const fn validate_create_buffer_access(buffer_type: u32, access_pattern: u32) -> bool {
    match buffer_type {
        GR_GPU_BUFFER_TYPE_VERTEX
        | GR_GPU_BUFFER_TYPE_INDEX
        | GR_GPU_BUFFER_TYPE_DRAW_INDIRECT => {
            access_pattern == GR_ACCESS_PATTERN_DYNAMIC
                || access_pattern == GR_ACCESS_PATTERN_STATIC
        }
        GR_GPU_BUFFER_TYPE_XFER_CPU_TO_GPU | GR_GPU_BUFFER_TYPE_UNIFORM => {
            access_pattern == GR_ACCESS_PATTERN_DYNAMIC
        }
        GR_GPU_BUFFER_TYPE_XFER_GPU_TO_CPU => {
            access_pattern == GR_ACCESS_PATTERN_DYNAMIC
                || access_pattern == GR_ACCESS_PATTERN_STREAM
        }
        _ => false,
    }
}

// ============================================================================
// 4. Overflow-Safe Arithmetic (matching SkSafeMath) & Transfer / Upload / Readback
// ============================================================================

#[inline]
pub const fn checked_gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

#[inline]
pub const fn checked_lcm(a: usize, b: usize) -> Option<usize> {
    if a == 0 || b == 0 {
        return Some(0);
    }
    let g = checked_gcd(a, b);
    (a / g).checked_mul(b)
}

#[inline]
pub const fn checked_align_up_non_pow2(x: usize, alignment: usize) -> Option<usize> {
    if alignment == 0 {
        return None;
    }
    let rem = x % alignment;
    if rem == 0 {
        Some(x)
    } else {
        x.checked_add(alignment - rem)
    }
}

/// Computes Skia's `SkMipmap::ComputeLevelCount(w, h) + 1` (total mip levels including base).
#[inline]
pub const fn compute_total_mip_levels(width: i32, height: i32, mipmapped: bool) -> i32 {
    if !mipmapped {
        return 1;
    }
    if width <= 0 || height <= 0 {
        return 1;
    }
    let max_dim = if width > height { width } else { height } as u32;
    let extra = (31 - max_dim.leading_zeros()) as i32;
    extra + 1
}

/// Planned `VkBufferMemoryBarrier` for vertex/index buffer transfers (`add_transfer_dst_buffer_mem_barrier`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferTransferBarrierPlan {
    pub needed: bool,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
    pub src_stage_flags: u32,
    pub dst_stage_flags: u32,
}

#[inline]
pub const fn plan_buffer_transfer_barrier(
    intended_type: u32,
    after: bool,
) -> BufferTransferBarrierPlan {
    if intended_type != GR_GPU_BUFFER_TYPE_INDEX && intended_type != GR_GPU_BUFFER_TYPE_VERTEX {
        return BufferTransferBarrierPlan {
            needed: false,
            src_access_mask: 0,
            dst_access_mask: 0,
            src_stage_flags: 0,
            dst_stage_flags: 0,
        };
    }

    let read_access = if intended_type == GR_GPU_BUFFER_TYPE_INDEX {
        VK_ACCESS_INDEX_READ_BIT
    } else {
        VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT
    };

    if !after {
        BufferTransferBarrierPlan {
            needed: true,
            src_access_mask: read_access,
            dst_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            src_stage_flags: VK_PIPELINE_STAGE_VERTEX_INPUT_BIT,
            dst_stage_flags: VK_PIPELINE_STAGE_TRANSFER_BIT,
        }
    } else {
        BufferTransferBarrierPlan {
            needed: true,
            src_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dst_access_mask: read_access,
            src_stage_flags: VK_PIPELINE_STAGE_TRANSFER_BIT,
            dst_stage_flags: VK_PIPELINE_STAGE_VERTEX_INPUT_BIT,
        }
    }
}

/// Planned `VkBufferImageCopy` fields for `onTransferPixelsTo()` / `onTransferPixelsFrom()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BufferImageCopyPlan {
    pub valid: bool,
    pub buffer_offset: u64,
    pub buffer_row_length: u32,
    pub buffer_image_height: u32,
    pub image_offset_x: i32,
    pub image_offset_y: i32,
    pub image_extent_w: u32,
    pub image_extent_h: u32,
}

#[inline]
pub const fn plan_transfer_pixels_to(
    bpp: usize,
    backend_bpp: usize,
    row_bytes_alignment: usize,
    buffer_offset: usize,
    row_bytes: usize,
    rect: IRect,
) -> BufferImageCopyPlan {
    let invalid = BufferImageCopyPlan {
        valid: false,
        buffer_offset: 0,
        buffer_row_length: 0,
        buffer_image_height: 0,
        image_offset_x: 0,
        image_offset_y: 0,
        image_extent_w: 0,
        image_extent_h: 0,
    };
    if bpp == 0 || backend_bpp != bpp {
        return invalid;
    }
    let Some(alignment) = checked_lcm(bpp, row_bytes_alignment) else {
        return invalid;
    };
    if alignment == 0 || (buffer_offset % alignment) != 0 {
        return invalid;
    }
    BufferImageCopyPlan {
        valid: true,
        buffer_offset: buffer_offset as u64,
        buffer_row_length: (row_bytes / bpp) as u32,
        buffer_image_height: 0,
        image_offset_x: rect.left,
        image_offset_y: rect.top,
        image_extent_w: rect.width() as u32,
        image_extent_h: rect.height() as u32,
    }
}

#[inline]
pub const fn plan_transfer_pixels_from(
    bpp: usize,
    row_bytes_alignment: usize,
    offset: usize,
    rect: IRect,
) -> BufferImageCopyPlan {
    let invalid = BufferImageCopyPlan {
        valid: false,
        buffer_offset: 0,
        buffer_row_length: 0,
        buffer_image_height: 0,
        image_offset_x: 0,
        image_offset_y: 0,
        image_extent_w: 0,
        image_extent_h: 0,
    };
    if bpp == 0 || rect.width() < 0 || rect.height() < 0 {
        return invalid;
    }
    let Some(alignment) = checked_lcm(bpp, row_bytes_alignment) else {
        return invalid;
    };
    let Some(row_bytes) = bpp.checked_mul(rect.width() as usize) else {
        return invalid;
    };
    let Some(aligned_row_bytes) = checked_align_up_non_pow2(row_bytes, alignment) else {
        return invalid;
    };
    BufferImageCopyPlan {
        valid: true,
        buffer_offset: offset as u64,
        buffer_row_length: (aligned_row_bytes / bpp) as u32,
        buffer_image_height: 0,
        image_offset_x: rect.left,
        image_offset_y: rect.top,
        image_extent_w: rect.width() as u32,
        image_extent_h: rect.height() as u32,
    }
}

/// Planned readback parameters for `GrVkGpu::onReadPixels()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReadPixelsPlan {
    pub valid: bool,
    pub tight_row_bytes: usize,
    pub trans_buffer_row_bytes: usize,
    pub total_buffer_size: usize,
    pub buffer_row_length: u32,
    pub image_offset_x: i32,
    pub image_offset_y: i32,
    pub image_extent_w: u32,
    pub image_extent_h: u32,
}

#[inline]
pub const fn plan_read_pixels(
    bpp: usize,
    format_bytes_per_block: usize,
    row_bytes_alignment: usize,
    rect: IRect,
) -> ReadPixelsPlan {
    let invalid = ReadPixelsPlan {
        valid: false,
        tight_row_bytes: 0,
        trans_buffer_row_bytes: 0,
        total_buffer_size: 0,
        buffer_row_length: 0,
        image_offset_x: 0,
        image_offset_y: 0,
        image_extent_w: 0,
        image_extent_h: 0,
    };
    if bpp == 0 || format_bytes_per_block != bpp || rect.width() <= 0 || rect.height() <= 0 {
        return invalid;
    }
    let w = rect.width() as usize;
    let h = rect.height() as usize;
    let Some(tight_row_bytes) = bpp.checked_mul(w) else {
        return invalid;
    };
    let Some(alignment) = checked_lcm(bpp, row_bytes_alignment) else {
        return invalid;
    };
    let Some(trans_buffer_row_bytes) = checked_align_up_non_pow2(tight_row_bytes, alignment) else {
        return invalid;
    };
    let Some(total_buffer_size) = trans_buffer_row_bytes.checked_mul(h) else {
        return invalid;
    };
    if total_buffer_size == 0 {
        return invalid;
    }
    ReadPixelsPlan {
        valid: true,
        tight_row_bytes,
        trans_buffer_row_bytes,
        total_buffer_size,
        buffer_row_length: (trans_buffer_row_bytes / bpp) as u32,
        image_offset_x: rect.left,
        image_offset_y: rect.top,
        image_extent_w: w as u32,
        image_extent_h: h as u32,
    }
}

/// Planned linear upload offset & size for `GrVkGpu::uploadTexDataLinear()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinearUploadPlan {
    pub offset: u64,
    pub size: u64,
    pub trim_row_bytes: usize,
}

#[inline]
pub const fn plan_linear_upload(
    bpp: usize,
    row_pitch: u64,
    rect: IRect,
) -> LinearUploadPlan {
    let offset = (rect.top as u64) * row_pitch + (rect.left as u64) * (bpp as u64);
    let size = (rect.height() as u64) * row_pitch;
    let trim_row_bytes = (rect.width() as usize) * bpp;
    LinearUploadPlan {
        offset,
        size,
        trim_row_bytes,
    }
}

/// Planned per-mip parameters for `GrVkGpu::uploadTexDataOptimal()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OptimalUploadMipPlan {
    pub valid: bool,
    pub trim_row_bytes: usize,
    pub aligned_row_bytes: usize,
    pub buffer_offset: u64,
    pub buffer_row_length: u32,
    pub buffer_image_height: u32,
}

#[inline]
pub const fn plan_optimal_upload_mip(
    bpp: usize,
    row_alignment: usize,
    current_width: i32,
    current_height: i32,
    slice_offset: usize,
    individual_mip_offset: usize,
) -> OptimalUploadMipPlan {
    let invalid = OptimalUploadMipPlan {
        valid: false,
        trim_row_bytes: 0,
        aligned_row_bytes: 0,
        buffer_offset: 0,
        buffer_row_length: 0,
        buffer_image_height: 0,
    };
    if bpp == 0 || current_width <= 0 || current_height <= 0 {
        return invalid;
    }
    let Some(trim_row_bytes) = (current_width as usize).checked_mul(bpp) else {
        return invalid;
    };
    let Some(aligned_row_bytes) = checked_align_up_non_pow2(trim_row_bytes, row_alignment) else {
        return invalid;
    };
    OptimalUploadMipPlan {
        valid: true,
        trim_row_bytes,
        aligned_row_bytes,
        buffer_offset: (slice_offset + individual_mip_offset) as u64,
        buffer_row_length: (aligned_row_bytes / bpp) as u32,
        buffer_image_height: current_height as u32,
    }
}

// ============================================================================
// 5. Image / Texture / RT Validation & Backend Surface Creation Planning
// ============================================================================

/// Validates a `GrVkImageInfo` for wrapping (`check_image_info()` in `GrVkGpu.cpp`).
#[inline]
pub const fn check_image_info(
    has_image: bool,
    has_memory: bool,
    needs_allocation: bool,
    image_layout: u32,
    supports_swapchain: bool,
    current_queue_family: u32,
    sharing_mode: u32,
    graphics_queue_index: u32,
    has_ycbcr: bool,
    supports_ycbcr: bool,
    ycbcr_has_external_format: bool,
    image_usage_flags: u32,
) -> bool {
    if !has_image {
        return false;
    }
    if !has_memory && needs_allocation {
        return false;
    }
    if image_layout == VK_IMAGE_LAYOUT_PRESENT_SRC_KHR && !supports_swapchain {
        return false;
    }
    if current_queue_family != VK_QUEUE_FAMILY_IGNORED
        && current_queue_family != VK_QUEUE_FAMILY_EXTERNAL
        && current_queue_family != VK_QUEUE_FAMILY_FOREIGN_EXT
    {
        if sharing_mode == VK_SHARING_MODE_EXCLUSIVE {
            if current_queue_family != graphics_queue_index {
                return false;
            }
        } else {
            return false;
        }
    }
    if has_ycbcr {
        if !supports_ycbcr {
            return false;
        }
        if ycbcr_has_external_format {
            return true;
        }
    }
    let req = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT;
    (image_usage_flags & req) == req
}

/// Validates a `GrVkImageInfo` for texture wrapping (`check_tex_image_info()` in `GrVkGpu.cpp`).
#[inline]
pub const fn check_tex_image_info(
    sample_count: u32,
    has_ycbcr_external_format: bool,
    image_tiling: u32,
    format_texturable_optimal: bool,
    format_texturable_linear: bool,
    supports_drm_format_modifiers: bool,
    image_usage_flags: u32,
) -> bool {
    if sample_count != 1 {
        return false;
    }
    if has_ycbcr_external_format {
        return true;
    }
    if image_tiling == VK_IMAGE_TILING_OPTIMAL {
        if !format_texturable_optimal {
            return false;
        }
    } else if image_tiling == VK_IMAGE_TILING_LINEAR {
        if !format_texturable_linear {
            return false;
        }
    } else if image_tiling == VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT {
        if !supports_drm_format_modifiers {
            return false;
        }
    } else {
        return false;
    }
    (image_usage_flags & VK_IMAGE_USAGE_SAMPLED_BIT) != 0
}

/// Validates a `GrVkImageInfo` for render target wrapping (`check_rt_image_info()` in `GrVkGpu.cpp`).
#[inline]
pub const fn check_rt_image_info(
    format_renderable: bool,
    resolve_only: bool,
    image_usage_flags: u32,
) -> bool {
    if !format_renderable {
        return false;
    }
    if !resolve_only && (image_usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) == 0 {
        return false;
    }
    true
}

/// Planned `GrVkImage::ImageDesc` parameters for `GrVkGpu::createVkImageForBackendSurface()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendSurfaceImagePlan {
    pub valid: bool,
    pub num_mip_levels: i32,
    pub sample_count: i32,
    pub usage_flags: u32,
}

#[inline]
pub const fn plan_backend_surface_image(
    context_is_protected: bool,
    requested_is_protected: bool,
    texturable: bool,
    renderable: bool,
    format_texturable: bool,
    requested_sample_cnt: i32,
    resolved_rt_sample_cnt: i32,
    width: i32,
    height: i32,
    mipmapped: bool,
) -> BackendSurfaceImagePlan {
    let invalid = BackendSurfaceImagePlan {
        valid: false,
        num_mip_levels: 0,
        sample_count: 0,
        usage_flags: 0,
    };
    if context_is_protected != requested_is_protected {
        return invalid;
    }
    if texturable && !format_texturable {
        return invalid;
    }
    if requested_sample_cnt > 1 && (texturable || !renderable) {
        return invalid;
    }
    let sample_count = if renderable {
        if resolved_rt_sample_cnt == 0 {
            return invalid;
        }
        resolved_rt_sample_cnt
    } else {
        requested_sample_cnt
    };

    let num_mip_levels = compute_total_mip_levels(width, height, mipmapped);
    let mut usage_flags = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT;
    if texturable {
        usage_flags |= VK_IMAGE_USAGE_SAMPLED_BIT;
    }
    if renderable {
        usage_flags |= VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT;
    }

    BackendSurfaceImagePlan {
        valid: true,
        num_mip_levels,
        sample_count,
        usage_flags,
    }
}

// ============================================================================
// 6. Level Clear Ranges, Mipmap Generation, Copy Strategy, Xfer & Mutable State
// ============================================================================

/// Contiguous mip-level clear range (`VkImageSubresourceRange` slice).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MipLevelRange {
    pub base_mip_level: u32,
    pub level_count: u32,
}

/// Coalesces set bits in `level_clear_mask` across `0..mip_levels` into contiguous mip runs.
/// Exact port of `GrVkGpu::onCreateTexture()` levelClearMask loop.
pub fn compute_level_clear_ranges(mip_levels: u32, level_clear_mask: u32) -> Vec<MipLevelRange> {
    let mut ranges: Vec<MipLevelRange> = Vec::new();
    let mut in_range = false;
    let limit = mip_levels.min(32);
    for i in 0..limit {
        if (level_clear_mask & (1u32 << i)) != 0 {
            if in_range {
                if let Some(last) = ranges.last_mut() {
                    last.level_count += 1;
                }
            } else {
                ranges.push(MipLevelRange {
                    base_mip_level: i,
                    level_count: 1,
                });
                in_range = true;
            }
        } else if in_range {
            in_range = false;
        }
    }
    ranges
}

/// One blit step in `GrVkGpu::onRegenerateMipMapLevels()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MipmapBlitStep {
    pub src_mip_level: u32,
    pub dst_mip_level: u32,
    pub src_width: i32,
    pub src_height: i32,
    pub dst_width: i32,
    pub dst_height: i32,
}

/// Plans all blit steps for regenerating mipmap levels `1..level_count`.
pub fn plan_mipmap_generation_steps(
    base_width: i32,
    base_height: i32,
    level_count: u32,
) -> Vec<MipmapBlitStep> {
    let mut steps = Vec::new();
    let mut width = base_width;
    let mut height = base_height;
    let mut mip_level = 1u32;
    while mip_level < level_count {
        let prev_width = width;
        let prev_height = height;
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        steps.push(MipmapBlitStep {
            src_mip_level: mip_level - 1,
            dst_mip_level: mip_level,
            src_width: prev_width,
            src_height: prev_height,
            dst_width: width,
            dst_height: height,
        });
        mip_level += 1;
    }
    steps
}

/// Strategy chosen by `GrVkGpu::onCopySurface()`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopySurfaceStrategy {
    Unsupported = 0,
    Resolve = 1,
    CopyImage = 2,
    Blit = 3,
}

#[inline]
pub const fn select_copy_surface_strategy(
    src_rect: IRect,
    dst_rect: IRect,
    can_resolve: bool,
    can_copy_image: bool,
    can_blit: bool,
) -> CopySurfaceStrategy {
    if src_rect.width() == dst_rect.width() && src_rect.height() == dst_rect.height() {
        if can_resolve {
            return CopySurfaceStrategy::Resolve;
        }
        if can_copy_image {
            return CopySurfaceStrategy::CopyImage;
        }
    }
    if can_blit {
        CopySurfaceStrategy::Blit
    } else {
        CopySurfaceStrategy::Unsupported
    }
}

/// Planned subpass self-dependency image barrier for `GrVkGpu::xferBarrier()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XferBarrierPlan {
    pub src_stage: u32,
    pub dst_stage: u32,
    pub src_access: u32,
    pub dst_access: u32,
    pub by_region: bool,
}

#[inline]
pub const fn plan_xfer_barrier(barrier_type: u32) -> XferBarrierPlan {
    if barrier_type == GR_XFER_BARRIER_TYPE_BLEND {
        XferBarrierPlan {
            src_stage: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            dst_stage: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            src_access: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            dst_access: VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT,
            by_region: true,
        }
    } else {
        XferBarrierPlan {
            src_stage: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            dst_stage: VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
            src_access: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            dst_access: VK_ACCESS_INPUT_ATTACHMENT_READ_BIT,
            by_region: true,
        }
    }
}

/// Validates and resolves a mutable texture state transition
/// (`set_layout_and_queue_from_mutable_state()` in `GrVkGpu.cpp`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MutableStateTransitionPlan {
    pub should_apply: bool,
    pub resolved_layout: u32,
    pub resolved_queue_family: u32,
}

#[inline]
pub const fn is_special_queue_family(queue_family_index: u32) -> bool {
    queue_family_index == VK_QUEUE_FAMILY_EXTERNAL
        || queue_family_index == VK_QUEUE_FAMILY_FOREIGN_EXT
}

#[inline]
pub const fn plan_mutable_state_transition(
    current_layout: u32,
    current_queue_family: u32,
    new_layout: u32,
    new_queue_family: u32,
) -> MutableStateTransitionPlan {
    let resolved_layout = if new_layout == VK_IMAGE_LAYOUT_UNDEFINED {
        current_layout
    } else {
        new_layout
    };
    if is_special_queue_family(current_queue_family) && is_special_queue_family(new_queue_family) {
        MutableStateTransitionPlan {
            should_apply: false,
            resolved_layout,
            resolved_queue_family: new_queue_family,
        }
    } else {
        MutableStateTransitionPlan {
            should_apply: true,
            resolved_layout,
            resolved_queue_family: new_queue_family,
        }
    }
}

/// Size check heuristic from `GrVkGpu::isTestingOnlyBackendTexture()`.
#[inline]
pub const fn is_testing_only_backend_texture_size(mem_req_size: u64) -> bool {
    mem_req_size > 0 && mem_req_size <= MAX_TESTING_ONLY_BACKEND_TEX_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characterization_and_backend_validation() {
        assert!(is_valid_characterization_for_vulkan(
            true, true, false, true, false, false
        ));
        assert!(!is_valid_characterization_for_vulkan(
            true, false, false, false, true, false
        ));
        assert!(is_valid_characterization_for_vulkan(
            false, false, true, false, true, true
        ));
        assert!(!is_valid_characterization_for_vulkan(
            false, false, true, false, false, false
        ));

        assert!(validate_vulkan_backend_handles(true, true, true, true, true));
        assert!(!validate_vulkan_backend_handles(true, true, false, true, true));
        assert!(validate_protected_context_support(false, false));
        assert!(!validate_protected_context_support(true, false));
        assert!(validate_protected_context_support(true, true));
    }

    #[test]
    fn ops_rp_setup_and_vk_result_classification() {
        let p = plan_ops_render_pass_setup(
            GR_XFER_BARRIER_FLAG_BLEND | GR_XFER_BARRIER_FLAG_TEXTURE,
            true,
            true,
            GR_LOAD_OP_LOAD,
            GR_STORE_OP_STORE,
        );
        assert_eq!(
            p.self_dep_flags,
            SELF_DEP_FLAG_FOR_NON_COHERENT_ADV_BLEND | SELF_DEP_FLAG_FOR_INPUT_ATTACHMENT
        );
        assert!(p.with_resolve);
        assert_eq!(p.load_from_resolve, LOAD_FROM_RESOLVE_LOAD);
        assert_eq!(p.local_color_load_op, GR_LOAD_OP_DISCARD);
        assert_eq!(p.local_color_store_op, GR_STORE_OP_DISCARD);
        assert_eq!(p.resolve_load_op, GR_LOAD_OP_LOAD);

        assert_eq!(
            classify_vk_result(VK_ERROR_DEVICE_LOST, false),
            VkResultAction::DeviceLostInvokeCallback
        );
        assert_eq!(
            classify_vk_result(VK_ERROR_DEVICE_LOST, true),
            VkResultAction::DeviceLostAlready
        );
        assert_eq!(
            classify_vk_result(VK_ERROR_UNKNOWN, false),
            VkResultAction::DeviceLostUnknownInvokeCallback
        );
        assert_eq!(
            classify_vk_result(VK_ERROR_OUT_OF_DEVICE_MEMORY, false),
            VkResultAction::OutOfMemory
        );
    }

    #[test]
    fn transfer_readback_and_mip_planning() {
        let p_to = plan_transfer_pixels_to(4, 4, 4, 16, 128, IRect::new(2, 3, 18, 19));
        assert!(p_to.valid);
        assert_eq!(p_to.buffer_row_length, 32);
        assert_eq!((p_to.image_extent_w, p_to.image_extent_h), (16, 16));

        // Misaligned offset fails
        let p_bad = plan_transfer_pixels_to(4, 4, 16, 8, 128, IRect::new(0, 0, 16, 16));
        assert!(!p_bad.valid);

        let rp = plan_read_pixels(3, 3, 4, IRect::new(1, 2, 6, 6)); // width 5, bpp 3 => tight 15, lcm(3,4)=12 => aligned 24
        assert!(rp.valid);
        assert_eq!(rp.tight_row_bytes, 15);
        assert_eq!(rp.trans_buffer_row_bytes, 24);
        assert_eq!(rp.buffer_row_length, 8);
        assert_eq!(rp.total_buffer_size, 96);

        let ranges = compute_level_clear_ranges(8, 0b1011_0110);
        assert_eq!(
            ranges,
            vec![
                MipLevelRange { base_mip_level: 1, level_count: 2 },
                MipLevelRange { base_mip_level: 4, level_count: 2 },
                MipLevelRange { base_mip_level: 7, level_count: 1 },
            ]
        );

        let steps = plan_mipmap_generation_steps(8, 4, 4);
        assert_eq!(steps.len(), 3);
        assert_eq!((steps[0].dst_width, steps[0].dst_height), (4, 2));
        assert_eq!((steps[1].dst_width, steps[1].dst_height), (2, 1));
        assert_eq!((steps[2].dst_width, steps[2].dst_height), (1, 1));
    }

    #[test]
    fn image_checks_and_copy_and_mutable_state() {
        assert!(check_image_info(
            true,
            true,
            true,
            VK_IMAGE_LAYOUT_UNDEFINED,
            false,
            VK_QUEUE_FAMILY_IGNORED,
            VK_SHARING_MODE_EXCLUSIVE,
            0,
            false,
            false,
            false,
            VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT
        ));
        assert!(!check_image_info(
            true,
            false,
            true,
            VK_IMAGE_LAYOUT_UNDEFINED,
            false,
            VK_QUEUE_FAMILY_IGNORED,
            VK_SHARING_MODE_EXCLUSIVE,
            0,
            false,
            false,
            false,
            VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT
        ));

        assert!(check_tex_image_info(
            1,
            false,
            VK_IMAGE_TILING_OPTIMAL,
            true,
            false,
            false,
            VK_IMAGE_USAGE_SAMPLED_BIT
        ));
        assert!(!check_tex_image_info(
            4,
            false,
            VK_IMAGE_TILING_OPTIMAL,
            true,
            false,
            false,
            VK_IMAGE_USAGE_SAMPLED_BIT
        ));

        assert_eq!(
            select_copy_surface_strategy(
                IRect::make_wh(32, 32),
                IRect::make_wh(32, 32),
                true,
                true,
                true
            ),
            CopySurfaceStrategy::Resolve
        );
        assert_eq!(
            select_copy_surface_strategy(
                IRect::make_wh(32, 32),
                IRect::make_wh(64, 64),
                true,
                true,
                true
            ),
            CopySurfaceStrategy::Blit
        );

        let mt = plan_mutable_state_transition(
            VK_IMAGE_LAYOUT_GENERAL,
            VK_QUEUE_FAMILY_EXTERNAL,
            VK_IMAGE_LAYOUT_UNDEFINED,
            VK_QUEUE_FAMILY_FOREIGN_EXT,
        );
        assert!(!mt.should_apply);
        assert_eq!(mt.resolved_layout, VK_IMAGE_LAYOUT_GENERAL);

        let mt2 = plan_mutable_state_transition(
            VK_IMAGE_LAYOUT_GENERAL,
            0,
            VK_IMAGE_LAYOUT_UNDEFINED,
            VK_QUEUE_FAMILY_EXTERNAL,
        );
        assert!(mt2.should_apply);
        assert_eq!(mt2.resolved_layout, VK_IMAGE_LAYOUT_GENERAL);
    }
}
