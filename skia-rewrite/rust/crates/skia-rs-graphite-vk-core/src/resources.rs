//! Safe Rust port of Graphite Vulkan resource planning and state logic:
//! - `VulkanBuffer.cpp` (creation plan, map/unmap ranges, `setBufferAccess` barrier & stage calc)
//! - `VulkanTexture.cpp` (`MakeVkImage` validation & plan, mip levels, `canUploadOnHost`,
//!   `uploadDataOnHost` copy regions)
//! - `VulkanImageView.cpp` (aspect mask & mip level plan)
//! - `VulkanSampler.cpp` (`VkSamplerCreateInfo` plan)
//! - `VulkanSharedContext.cpp` (context validation, pipeline cache header validation,
//!   `syncPipelineData` sizing/skip logic, `checkVkResult` action classification)

use skia_rs_graphite_core::texture_format::TextureFormat;

use crate::utils::get_vk_image_aspect_flags;
use crate::vk_constants::*;

// ============================================================================
// VulkanBuffer (`VulkanBuffer.cpp`)
// ============================================================================

/// Planned buffer creation parameters mirroring `VulkanBuffer::Make`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VulkanBufferCreatePlan {
    pub valid: bool,
    pub is_query_abort: bool,
    pub is_protected: bool,
    pub requires_mappable: bool,
    pub alloc_usage: u32,
    pub create_flags: u32,
    pub usage_flags: u32,
    pub used_for_cpu_read: bool,
}

/// Exact port of `VulkanBuffer::Make` buffer creation planning.
pub const fn plan_vulkan_buffer_create(
    size: usize,
    buffer_type: BufferType,
    access_pattern: AccessPattern,
    context_is_protected: bool,
    gpu_only_buffers_more_performant: bool,
) -> VulkanBufferCreatePlan {
    if size == 0 {
        return VulkanBufferCreatePlan {
            valid: false,
            is_query_abort: false,
            is_protected: false,
            requires_mappable: false,
            alloc_usage: 0,
            create_flags: 0,
            usage_flags: 0,
            used_for_cpu_read: false,
        };
    }

    if matches!(buffer_type, BufferType::Query) {
        return VulkanBufferCreatePlan {
            valid: false,
            is_query_abort: true,
            is_protected: false,
            requires_mappable: false,
            alloc_usage: 0,
            create_flags: 0,
            usage_flags: 0,
            used_for_cpu_read: false,
        };
    }

    let is_protected = context_is_protected
        && matches!(
            access_pattern,
            AccessPattern::GpuOnly | AccessPattern::GpuOnlyCopySrc
        )
        && !matches!(buffer_type, BufferType::Vertex | BufferType::Index);

    let requires_mappable = !is_protected
        && (matches!(access_pattern, AccessPattern::HostVisible)
            || !gpu_only_buffers_more_performant);

    let alloc_usage = match buffer_type {
        BufferType::XferCpuToGpu => AllocBufferUsage::TransfersFromCpuToGpu,
        BufferType::XferGpuToCpu => AllocBufferUsage::TransfersFromGpuToCpu,
        _ => {
            if requires_mappable {
                AllocBufferUsage::CpuWritesGpuReads
            } else {
                AllocBufferUsage::GpuOnly
            }
        }
    };

    let mut usage_flags = match buffer_type {
        BufferType::Vertex => VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
        BufferType::Index => VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
        BufferType::Storage => {
            VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        }
        BufferType::Indirect => {
            VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT
                | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT
                | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        }
        BufferType::VertexStorage => {
            VK_BUFFER_USAGE_VERTEX_BUFFER_BIT
                | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT
                | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        }
        BufferType::IndexStorage => {
            VK_BUFFER_USAGE_INDEX_BUFFER_BIT
                | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT
                | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        }
        BufferType::Uniform => VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT,
        BufferType::XferCpuToGpu => VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
        BufferType::XferGpuToCpu => VK_BUFFER_USAGE_TRANSFER_DST_BIT,
        BufferType::Query => 0,
    };

    if !requires_mappable
        || matches!(
            access_pattern,
            AccessPattern::GpuOnly | AccessPattern::GpuOnlyCopySrc
        )
    {
        usage_flags |= VK_BUFFER_USAGE_TRANSFER_DST_BIT;
    }

    if matches!(access_pattern, AccessPattern::GpuOnlyCopySrc) {
        usage_flags |= VK_BUFFER_USAGE_TRANSFER_SRC_BIT;
    }

    VulkanBufferCreatePlan {
        valid: true,
        is_query_abort: false,
        is_protected,
        requires_mappable,
        alloc_usage: alloc_usage as u32,
        create_flags: if is_protected {
            VK_BUFFER_CREATE_PROTECTED_BIT
        } else {
            0
        },
        usage_flags,
        used_for_cpu_read: matches!(buffer_type, BufferType::XferGpuToCpu),
    }
}

const K_BUFFER_WRITE_ACCESS_FLAGS: u32 =
    VK_ACCESS_TRANSFER_WRITE_BIT | VK_ACCESS_SHADER_WRITE_BIT | VK_ACCESS_HOST_WRITE_BIT;

/// Exact port of `access_to_pipeline_src_stage_flags` in `VulkanBuffer.cpp`.
#[inline]
pub const fn buffer_access_to_pipeline_src_stage_flags(src_access: u32) -> u32 {
    if src_access == 0 {
        return VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT;
    }
    let mut stage_mask = 0u32;
    if (src_access & (VK_ACCESS_TRANSFER_READ_BIT | VK_ACCESS_TRANSFER_WRITE_BIT)) != 0 {
        stage_mask |= VK_PIPELINE_STAGE_TRANSFER_BIT;
    }
    if (src_access & VK_ACCESS_UNIFORM_READ_BIT) != 0 {
        stage_mask |=
            VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
    }
    if (src_access & VK_ACCESS_SHADER_WRITE_BIT) != 0 {
        stage_mask |= VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
    }
    if (src_access & VK_ACCESS_SHADER_READ_BIT) != 0 {
        stage_mask |= VK_PIPELINE_STAGE_VERTEX_SHADER_BIT
            | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT
            | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
    }
    if (src_access & (VK_ACCESS_INDEX_READ_BIT | VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT)) != 0 {
        stage_mask |= VK_PIPELINE_STAGE_VERTEX_INPUT_BIT;
    }
    if (src_access & VK_ACCESS_INDIRECT_COMMAND_READ_BIT) != 0 {
        stage_mask |= VK_PIPELINE_STAGE_DRAW_INDIRECT_BIT;
    }
    if (src_access & (VK_ACCESS_HOST_READ_BIT | VK_ACCESS_HOST_WRITE_BIT)) != 0 {
        stage_mask |= VK_PIPELINE_STAGE_HOST_BIT;
    }
    stage_mask
}

/// Exact port of `access_is_read_only` in `VulkanBuffer.cpp`.
#[inline]
pub const fn buffer_access_is_read_only(access: u32) -> bool {
    (access & K_BUFFER_WRITE_ACCESS_FLAGS) == 0
}

/// Planned buffer memory barrier result from [`plan_buffer_access_barrier`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct BufferAccessBarrierPlan {
    pub needs_barrier: bool,
    pub src_stage_mask: u32,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
}

/// Exact port of `VulkanBuffer::setBufferAccess`.
#[inline]
pub const fn plan_buffer_access_barrier(
    current_access: u32,
    dst_access: u32,
) -> BufferAccessBarrierPlan {
    let src_stage_mask = buffer_access_to_pipeline_src_stage_flags(current_access);
    let mut needs_barrier = true;

    if src_stage_mask == VK_PIPELINE_STAGE_HOST_BIT {
        needs_barrier = false;
    } else if buffer_access_is_read_only(current_access) && buffer_access_is_read_only(dst_access) {
        if current_access == dst_access {
            needs_barrier = false;
        }
    }

    BufferAccessBarrierPlan {
        needs_barrier,
        src_stage_mask,
        src_access_mask: current_access,
        dst_access_mask: dst_access,
    }
}

// ============================================================================
// VulkanTexture (`VulkanTexture.cpp`)
// ============================================================================

/// Exact port of `SkMipmap::ComputeLevelCount(w, h) + 1`.
#[inline]
pub const fn compute_mip_level_count(width: i32, height: i32, mipmapped: bool) -> u32 {
    if !mipmapped {
        return 1;
    }
    if width < 1 || height < 1 {
        return 1;
    }
    let largest = if width > height { width } else { height } as u32;
    if largest < 2 {
        return 1;
    }
    let leading_zeros = largest.leading_zeros();
    let significant_bits = 32 - leading_zeros;
    // ComputeLevelCount returns significant_bits - 1, then + 1 for base level = significant_bits.
    significant_bits
}

/// Error code for `VulkanTexture::MakeVkImage` validation.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextureCreateError {
    Ok = 0,
    EmptyDimensions = 1,
    TooLarge = 2,
    ProtectedMismatch = 3,
}

/// Planned `VkImageCreateInfo` + allocation flags mirroring `VulkanTexture::MakeVkImage`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VulkanImageCreatePlan {
    pub error: u32,
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub initial_layout: u32,
    pub samples: u32,
    pub force_dedicated_memory: bool,
    pub use_lazy_allocation: bool,
}

/// Exact port of `VulkanTexture::MakeVkImage` validation & parameter computation.
#[allow(clippy::too_many_arguments)]
pub const fn plan_vulkan_image_create(
    width: i32,
    height: i32,
    max_texture_size: i32,
    info_is_protected: bool,
    caps_protected_support: bool,
    image_tiling: u32,
    sample_count: u8,
    mipmapped: bool,
    image_usage_flags: u32,
    should_always_use_dedicated_memory: bool,
) -> VulkanImageCreatePlan {
    if width <= 0 || height <= 0 {
        return VulkanImageCreatePlan {
            error: TextureCreateError::EmptyDimensions as u32,
            width: 0,
            height: 0,
            mip_levels: 0,
            initial_layout: VK_IMAGE_LAYOUT_UNDEFINED,
            samples: 0,
            force_dedicated_memory: false,
            use_lazy_allocation: false,
        };
    }
    if width > max_texture_size || height > max_texture_size {
        return VulkanImageCreatePlan {
            error: TextureCreateError::TooLarge as u32,
            width: 0,
            height: 0,
            mip_levels: 0,
            initial_layout: VK_IMAGE_LAYOUT_UNDEFINED,
            samples: 0,
            force_dedicated_memory: false,
            use_lazy_allocation: false,
        };
    }
    if info_is_protected != caps_protected_support {
        return VulkanImageCreatePlan {
            error: TextureCreateError::ProtectedMismatch as u32,
            width: 0,
            height: 0,
            mip_levels: 0,
            initial_layout: VK_IMAGE_LAYOUT_UNDEFINED,
            samples: 0,
            force_dedicated_memory: false,
            use_lazy_allocation: false,
        };
    }

    let is_linear = image_tiling == VK_IMAGE_TILING_LINEAR;
    let initial_layout = if is_linear {
        VK_IMAGE_LAYOUT_PREINITIALIZED
    } else {
        VK_IMAGE_LAYOUT_UNDEFINED
    };

    let mip_levels = compute_mip_level_count(width, height, mipmapped);
    let use_lazy_allocation = (image_usage_flags & VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT) != 0;

    VulkanImageCreatePlan {
        error: TextureCreateError::Ok as u32,
        width: width as u32,
        height: height as u32,
        mip_levels,
        initial_layout,
        samples: sample_count as u32,
        force_dedicated_memory: should_always_use_dedicated_memory,
        use_lazy_allocation,
    }
}

/// Exact port of `VulkanTexture::canUploadOnHost`.
#[inline]
pub const fn texture_can_upload_on_host(
    image_usage_flags: u32,
    is_shareable: bool,
    is_busy_on_gpu: bool,
    current_layout: u32,
) -> bool {
    if (image_usage_flags & VK_IMAGE_USAGE_HOST_TRANSFER_BIT) == 0 {
        return false;
    }
    if is_shareable || is_busy_on_gpu {
        return false;
    }
    current_layout == VK_IMAGE_LAYOUT_UNDEFINED
}

/// Exact port of `VulkanTexture::supportsInputAttachmentUsage`.
#[inline]
pub const fn texture_supports_input_attachment_usage(image_usage_flags: u32) -> bool {
    (image_usage_flags & VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT) != 0
}

/// Planned single mip region for `VulkanTexture::uploadDataOnHost`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct HostUploadCopyRegionPlan {
    pub memory_row_length: u32,
    pub aspect_mask: u32,
    pub mip_level: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub extent_width: u32,
    pub extent_height: u32,
}

/// Exact port of `VulkanTexture::uploadDataOnHost` mip copy region calculation.
pub fn plan_host_upload_copy_regions(
    format: TextureFormat,
    dst_x: i32,
    dst_y: i32,
    dst_width: i32,
    dst_height: i32,
    row_bytes: &[usize],
    bytes_per_block: i32,
) -> Vec<HostUploadCopyRegionPlan> {
    let aspect_mask = get_vk_image_aspect_flags(format);
    let mut regions = Vec::with_capacity(row_bytes.len());
    let mut cur_w = dst_width;
    let mut cur_h = dst_height;
    let bpp = if bytes_per_block > 0 {
        bytes_per_block as usize
    } else {
        1
    };

    for (mip_level, &rb) in row_bytes.iter().enumerate() {
        regions.push(HostUploadCopyRegionPlan {
            memory_row_length: (rb / bpp) as u32,
            aspect_mask,
            mip_level: mip_level as u32,
            offset_x: dst_x,
            offset_y: dst_y,
            extent_width: cur_w as u32,
            extent_height: cur_h as u32,
        });
        cur_w = (cur_w / 2).max(1);
        cur_h = (cur_h / 2).max(1);
    }
    regions
}

// ============================================================================
// VulkanImageView (`VulkanImageView.cpp`)
// ============================================================================

/// Planned `VkImageViewCreateInfo` fields mirroring `VulkanImageView::Make`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VulkanImageViewPlan {
    pub aspect_flags: u32,
    pub mip_levels: u32,
}

/// Exact port of `VulkanImageView::Make` aspect flag and mip level determination.
#[inline]
pub const fn plan_vulkan_image_view(
    vk_format: u32,
    usage: ImageViewUsage,
    requested_mip_levels: u32,
) -> VulkanImageViewPlan {
    match usage {
        ImageViewUsage::Attachment => {
            let aspect_flags = match vk_format {
                VK_FORMAT_S8_UINT => VK_IMAGE_ASPECT_STENCIL_BIT,
                VK_FORMAT_D16_UNORM | VK_FORMAT_D32_SFLOAT => VK_IMAGE_ASPECT_DEPTH_BIT,
                VK_FORMAT_D24_UNORM_S8_UINT | VK_FORMAT_D32_SFLOAT_S8_UINT => {
                    VK_IMAGE_ASPECT_STENCIL_BIT | VK_IMAGE_ASPECT_DEPTH_BIT
                }
                _ => VK_IMAGE_ASPECT_COLOR_BIT,
            };
            VulkanImageViewPlan {
                aspect_flags,
                mip_levels: 1,
            }
        }
        ImageViewUsage::ShaderInput => VulkanImageViewPlan {
            aspect_flags: VK_IMAGE_ASPECT_COLOR_BIT,
            mip_levels: requested_mip_levels,
        },
    }
}

// ============================================================================
// VulkanSampler (`VulkanSampler.cpp`)
// ============================================================================

/// Exact port of `tile_mode_to_vk_sampler_address`.
#[inline]
pub const fn tile_mode_to_vk_sampler_address(tile_mode: TileMode) -> u32 {
    match tile_mode {
        TileMode::Clamp => VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        TileMode::Repeat => VK_SAMPLER_ADDRESS_MODE_REPEAT,
        TileMode::Mirror => VK_SAMPLER_ADDRESS_MODE_MIRRORED_REPEAT,
        TileMode::Decal => VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER,
    }
}

/// Planned `VkSamplerCreateInfo` fields mirroring `VulkanSampler::Make`.
#[derive(Copy, Clone, Debug, PartialEq)]
#[repr(C)]
pub struct VulkanSamplerCreatePlan {
    pub mag_filter: u32,
    pub min_filter: u32,
    pub mipmap_mode: u32,
    pub address_mode_u: u32,
    pub address_mode_v: u32,
    pub address_mode_w: u32,
    pub mip_lod_bias: f32,
    pub anisotropy_enable: u32,
    pub max_anisotropy: f32,
    pub compare_enable: u32,
    pub compare_op: u32,
    pub min_lod: f32,
    pub max_lod: f32,
    pub border_color: u32,
    pub unnormalized_coordinates: u32,
}

/// Exact port of `VulkanSampler::Make`.
#[inline]
pub const fn plan_vulkan_sampler_create(
    filter_mode: FilterMode,
    mipmap_mode: MipmapMode,
    tile_mode_x: TileMode,
    tile_mode_y: TileMode,
    has_required_ycbcr_filter: bool,
    required_ycbcr_filter: u32,
) -> VulkanSamplerCreatePlan {
    let min_mag_filter = if has_required_ycbcr_filter {
        required_ycbcr_filter
    } else {
        match filter_mode {
            FilterMode::Nearest => VK_FILTER_NEAREST,
            FilterMode::Linear => VK_FILTER_LINEAR,
        }
    };

    let vk_mipmap_mode = match mipmap_mode {
        // Upstream intentionally uses LINEAR for kNone (Chrome pixel test compatibility)
        // and sets maxLod = 0.0f to disable mipmapping.
        MipmapMode::None => VK_SAMPLER_MIPMAP_MODE_LINEAR,
        MipmapMode::Nearest => VK_SAMPLER_MIPMAP_MODE_NEAREST,
        MipmapMode::Linear => VK_SAMPLER_MIPMAP_MODE_LINEAR,
    };

    let max_lod = match mipmap_mode {
        MipmapMode::None => 0.0f32,
        MipmapMode::Nearest | MipmapMode::Linear => VK_LOD_CLAMP_NONE,
    };

    VulkanSamplerCreatePlan {
        mag_filter: min_mag_filter,
        min_filter: min_mag_filter,
        mipmap_mode: vk_mipmap_mode,
        address_mode_u: tile_mode_to_vk_sampler_address(tile_mode_x),
        address_mode_v: tile_mode_to_vk_sampler_address(tile_mode_y),
        address_mode_w: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        mip_lod_bias: 0.0,
        anisotropy_enable: VK_FALSE,
        max_anisotropy: 1.0,
        compare_enable: VK_FALSE,
        compare_op: VK_COMPARE_OP_NEVER,
        min_lod: 0.0,
        max_lod,
        border_color: VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK,
        unnormalized_coordinates: VK_FALSE,
    }
}

// ============================================================================
// VulkanSharedContext (`VulkanSharedContext.cpp`)
// ============================================================================

/// Validation result for `VulkanSharedContext::Make`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SharedContextValidation {
    Ok = 0,
    NullHandle = 1,
    MissingGetProc = 2,
}

/// Exact port of initial handle validation in `VulkanSharedContext::Make`.
#[inline]
pub const fn validate_shared_context_handles(
    has_instance: bool,
    has_phys_device: bool,
    has_device: bool,
    has_queue: bool,
    has_get_proc: bool,
) -> SharedContextValidation {
    if !has_instance || !has_phys_device || !has_device || !has_queue {
        return SharedContextValidation::NullHandle;
    }
    if !has_get_proc {
        return SharedContextValidation::MissingGetProc;
    }
    SharedContextValidation::Ok
}

/// Checks whether a Vulkan pipeline cache blob has a valid v1 header matching the device's
/// `vendorID`, `deviceID`, and `pipelineCacheUUID`.
/// Exact port of `VulkanSharedContext::createPipelineCache` header check.
pub fn validate_pipeline_cache_v1_header(
    data: &[u8],
    vendor_id: u32,
    device_id: u32,
    pipeline_cache_uuid: &[u8; VK_UUID_SIZE],
) -> bool {
    if data.len() < VK_PIPELINE_CACHE_V1_HEADER_SIZE {
        return false;
    }
    let header_version = u32::from_ne_bytes([data[4], data[5], data[6], data[7]]);
    if header_version != VK_PIPELINE_CACHE_HEADER_VERSION_ONE {
        return false;
    }
    let cached_vendor = u32::from_ne_bytes([data[8], data[9], data[10], data[11]]);
    let cached_device = u32::from_ne_bytes([data[12], data[13], data[14], data[15]]);
    let cached_uuid = &data[16..16 + VK_UUID_SIZE];

    cached_vendor == vendor_id && cached_device == device_id && cached_uuid == pipeline_cache_uuid
}

/// Checks whether a pipeline cache blob is large enough and has header version 1 (so querying
/// physical device properties is worthwhile).
pub fn pipeline_cache_has_v1_header(data: &[u8]) -> bool {
    if data.len() < VK_PIPELINE_CACHE_V1_HEADER_SIZE {
        return false;
    }
    let header_version = u32::from_ne_bytes([data[4], data[5], data[6], data[7]]);
    header_version == VK_PIPELINE_CACHE_HEADER_VERSION_ONE
}

/// Decision for `VulkanSharedContext::syncPipelineData`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct SyncPipelineDataPlan {
    pub should_read_data: bool,
    pub capped_size: usize,
}

/// Exact port of `VulkanSharedContext::syncPipelineData` size & skip decision.
#[inline]
pub const fn plan_sync_pipeline_data(
    supports_cache_control: bool,
    last_known_size: usize,
    orig_data_size: usize,
    max_size: usize,
) -> SyncPipelineDataPlan {
    if !supports_cache_control && last_known_size == orig_data_size {
        return SyncPipelineDataPlan {
            should_read_data: false,
            capped_size: 0,
        };
    }
    let capped_size = if orig_data_size < max_size {
        orig_data_size
    } else {
        max_size
    };
    SyncPipelineDataPlan {
        should_read_data: true,
        capped_size,
    }
}

/// Classification of `VkResult` matching `VulkanSharedContext::checkVkResult`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VkResultAction {
    Success = 0,
    DeviceLost = 1,
    UnknownError = 2,
    OutOfMemory = 3,
    OtherError = 4,
}

/// Exact port of `VulkanSharedContext::checkVkResult` switch classification.
#[inline]
pub const fn classify_vk_result(vk_result: i32) -> VkResultAction {
    match vk_result {
        VK_SUCCESS => VkResultAction::Success,
        VK_ERROR_DEVICE_LOST => VkResultAction::DeviceLost,
        VK_ERROR_UNKNOWN => VkResultAction::UnknownError,
        VK_ERROR_OUT_OF_DEVICE_MEMORY | VK_ERROR_OUT_OF_HOST_MEMORY => VkResultAction::OutOfMemory,
        _ => VkResultAction::OtherError,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_buffer_create_plan_protected_and_usage() {
        // Vertex buffer cannot be protected even in protected context.
        let vtx = plan_vulkan_buffer_create(
            1024,
            BufferType::Vertex,
            AccessPattern::GpuOnly,
            true,
            true,
        );
        assert!(vtx.valid);
        assert!(!vtx.is_protected);
        assert!(!vtx.requires_mappable);
        assert_eq!(vtx.alloc_usage, AllocBufferUsage::GpuOnly as u32);
        assert_eq!(vtx.create_flags, 0);
        assert_eq!(
            vtx.usage_flags,
            VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        );

        // Storage buffer in protected context with GpuOnly IS protected.
        let ssbo = plan_vulkan_buffer_create(
            2048,
            BufferType::Storage,
            AccessPattern::GpuOnly,
            true,
            false,
        );
        assert!(ssbo.valid);
        assert!(ssbo.is_protected);
        assert!(!ssbo.requires_mappable);
        assert_eq!(ssbo.create_flags, VK_BUFFER_CREATE_PROTECTED_BIT);
        assert_eq!(ssbo.alloc_usage, AllocBufferUsage::GpuOnly as u32);

        // GpuOnlyCopySrc adds TRANSFER_SRC_BIT.
        let copy_src = plan_vulkan_buffer_create(
            256,
            BufferType::Uniform,
            AccessPattern::GpuOnlyCopySrc,
            false,
            true,
        );
        assert_eq!(
            copy_src.usage_flags,
            VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT
                | VK_BUFFER_USAGE_TRANSFER_DST_BIT
                | VK_BUFFER_USAGE_TRANSFER_SRC_BIT
        );

        // Zero size rejected; query buffer triggers abort flag.
        assert!(!plan_vulkan_buffer_create(0, BufferType::Vertex, AccessPattern::GpuOnly, false, false).valid);
        let q = plan_vulkan_buffer_create(64, BufferType::Query, AccessPattern::GpuOnly, false, false);
        assert!(!q.valid && q.is_query_abort);
    }

    #[test]
    fn test_buffer_access_barriers() {
        // Host -> anything needs no barrier.
        let b0 = plan_buffer_access_barrier(VK_ACCESS_HOST_WRITE_BIT, VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT);
        assert!(!b0.needs_barrier);
        assert_eq!(b0.src_stage_mask, VK_PIPELINE_STAGE_HOST_BIT);

        // Same read-only access needs no barrier.
        let b1 = plan_buffer_access_barrier(VK_ACCESS_UNIFORM_READ_BIT, VK_ACCESS_UNIFORM_READ_BIT);
        assert!(!b1.needs_barrier);

        // Different read-only access DOES emit barrier (per upstream comment).
        let b2 = plan_buffer_access_barrier(VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT, VK_ACCESS_TRANSFER_READ_BIT);
        assert!(b2.needs_barrier);
        assert_eq!(b2.src_stage_mask, VK_PIPELINE_STAGE_VERTEX_INPUT_BIT);

        // Write -> read emits barrier.
        let b3 = plan_buffer_access_barrier(VK_ACCESS_SHADER_WRITE_BIT, VK_ACCESS_INDIRECT_COMMAND_READ_BIT);
        assert!(b3.needs_barrier);
        assert_eq!(b3.src_stage_mask, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT);
    }

    #[test]
    fn test_compute_mip_level_count() {
        assert_eq!(compute_mip_level_count(256, 256, false), 1);
        assert_eq!(compute_mip_level_count(1, 1, true), 1);
        assert_eq!(compute_mip_level_count(2, 1, true), 2);
        assert_eq!(compute_mip_level_count(4, 4, true), 3);
        assert_eq!(compute_mip_level_count(256, 128, true), 9);
        assert_eq!(compute_mip_level_count(100, 100, true), 7);
    }

    #[test]
    fn test_image_create_plan_and_host_upload() {
        let p = plan_vulkan_image_create(
            64,
            32,
            4096,
            false,
            false,
            VK_IMAGE_TILING_OPTIMAL,
            4,
            true,
            VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT,
            false,
        );
        assert_eq!(p.error, TextureCreateError::Ok as u32);
        assert_eq!(p.mip_levels, 7);
        assert_eq!(p.initial_layout, VK_IMAGE_LAYOUT_UNDEFINED);
        assert!(p.use_lazy_allocation);

        assert!(texture_can_upload_on_host(
            VK_IMAGE_USAGE_HOST_TRANSFER_BIT,
            false,
            false,
            VK_IMAGE_LAYOUT_UNDEFINED
        ));
        assert!(!texture_can_upload_on_host(
            VK_IMAGE_USAGE_HOST_TRANSFER_BIT,
            false,
            false,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL
        ));

        let regions = plan_host_upload_copy_regions(
            TextureFormat::RGBA8,
            0,
            0,
            8,
            4,
            &[32, 16, 8, 4],
            4,
        );
        assert_eq!(regions.len(), 4);
        assert_eq!((regions[0].extent_width, regions[0].extent_height, regions[0].memory_row_length), (8, 4, 8));
        assert_eq!((regions[1].extent_width, regions[1].extent_height), (4, 2));
        assert_eq!((regions[2].extent_width, regions[2].extent_height), (2, 1));
        assert_eq!((regions[3].extent_width, regions[3].extent_height), (1, 1));
    }

    #[test]
    fn test_image_view_and_sampler_plans() {
        let att_ds = plan_vulkan_image_view(VK_FORMAT_D24_UNORM_S8_UINT, ImageViewUsage::Attachment, 5);
        assert_eq!(att_ds.aspect_flags, VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT);
        assert_eq!(att_ds.mip_levels, 1);

        let sampled = plan_vulkan_image_view(VK_FORMAT_D24_UNORM_S8_UINT, ImageViewUsage::ShaderInput, 5);
        assert_eq!(sampled.aspect_flags, VK_IMAGE_ASPECT_COLOR_BIT);
        assert_eq!(sampled.mip_levels, 5);

        let s = plan_vulkan_sampler_create(
            FilterMode::Linear,
            MipmapMode::None,
            TileMode::Repeat,
            TileMode::Decal,
            true,
            VK_FILTER_NEAREST,
        );
        assert_eq!(s.min_filter, VK_FILTER_NEAREST);
        assert_eq!(s.mag_filter, VK_FILTER_NEAREST);
        assert_eq!(s.mipmap_mode, VK_SAMPLER_MIPMAP_MODE_LINEAR);
        assert_eq!(s.max_lod, 0.0);
        assert_eq!(s.address_mode_u, VK_SAMPLER_ADDRESS_MODE_REPEAT);
        assert_eq!(s.address_mode_v, VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER);
    }

    #[test]
    fn test_pipeline_cache_v1_header_validation() {
        let uuid = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let mut blob = Vec::new();
        blob.extend_from_slice(&(VK_PIPELINE_CACHE_V1_HEADER_SIZE as u32).to_ne_bytes());
        blob.extend_from_slice(&VK_PIPELINE_CACHE_HEADER_VERSION_ONE.to_ne_bytes());
        blob.extend_from_slice(&K_NVIDIA_VK_VENDOR.to_ne_bytes());
        blob.extend_from_slice(&0x1234u32.to_ne_bytes());
        blob.extend_from_slice(&uuid);
        assert!(pipeline_cache_has_v1_header(&blob));
        assert!(validate_pipeline_cache_v1_header(&blob, K_NVIDIA_VK_VENDOR, 0x1234, &uuid));
        assert!(!validate_pipeline_cache_v1_header(&blob, K_AMD_VK_VENDOR, 0x1234, &uuid));
    }
}
