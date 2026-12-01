//! Safe Rust implementation of `GrVkImage.cpp`, `GrVkImageView.cpp`, `GrVkTexture.cpp`,
//! `GrVkRenderTarget.cpp`, and `GrVkTextureRenderTarget.cpp` algorithmic logic.
//!
//! Covers image usage flag derivation, `VkImageCreateInfo` planning, `VkImageView` aspect
//! selection, layout -> pipeline stage & access mask conversion, image layout & queue family
//! barrier transition solving, `prepareForPresent` layout selection, render-pass feature index
//! encoding, attachments descriptor construction/reconstruction, and texture/RT wrapping rules.

use skia_rs_gpu_vk_shared::utils::sample_count_to_vk_sample_count;
use skia_rs_gpu_vk_shared::vk_types::{
    VK_FORMAT_D24_UNORM_S8_UINT, VK_FORMAT_D32_SFLOAT_S8_UINT, VK_FORMAT_S8_UINT,
};

use crate::render_pass::{
    AttachmentDesc, AttachmentsDescriptor, LoadFromResolve, ATTACHMENT_FLAG_COLOR,
    ATTACHMENT_FLAG_RESOLVE, ATTACHMENT_FLAG_STENCIL, SELF_DEP_FOR_INPUT_ATTACHMENT,
    SELF_DEP_FOR_NON_COHERENT_ADV_BLEND,
};
use crate::vk_constants::{
    GR_ATTACHMENT_USAGE_COLOR, GR_ATTACHMENT_USAGE_STENCIL, GR_ATTACHMENT_USAGE_TEXTURE,
    VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
    VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_ASPECT_DEPTH_BIT,
    VK_IMAGE_ASPECT_STENCIL_BIT, VK_IMAGE_CREATE_PROTECTED_BIT,
    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
    VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_PREINITIALIZED, VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
    VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_TILING_LINEAR,
    VK_IMAGE_TILING_OPTIMAL, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
    VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT, VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT,
    VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
    VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
    VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
    VK_PIPELINE_STAGE_HOST_BIT, VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
    VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_EXTERNAL,
    VK_QUEUE_FAMILY_FOREIGN_EXT, VK_QUEUE_FAMILY_IGNORED, VK_SHARING_MODE_EXCLUSIVE,
};

// ============================================================================
// GrVkImage usage flags & InitImageInfo planning
// ============================================================================

/// Returns `VkImageUsageFlags` for `GrVkImage::MakeStencil`.
#[inline]
pub const fn stencil_image_usage_flags() -> u32 {
    VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT
}

/// Returns `VkImageUsageFlags` for `GrVkImage::MakeMSAA`.
#[inline]
pub const fn msaa_image_usage_flags(memoryless: bool) -> u32 {
    if memoryless {
        VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT
    } else {
        VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
            | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
            | VK_IMAGE_USAGE_TRANSFER_DST_BIT
    }
}

/// Attachment + Vulkan usage flags for `GrVkImage::MakeTexture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct TextureImageUsagePlan {
    pub attachment_usages: u8,
    pub vk_usage_flags: u32,
}

#[inline]
pub const fn texture_image_usage_plan(renderable: bool) -> TextureImageUsagePlan {
    let mut attachment_usages = GR_ATTACHMENT_USAGE_TEXTURE;
    let mut vk_usage_flags = VK_IMAGE_USAGE_SAMPLED_BIT
        | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
        | VK_IMAGE_USAGE_TRANSFER_DST_BIT;
    if renderable {
        attachment_usages |= GR_ATTACHMENT_USAGE_COLOR;
        vk_usage_flags |= VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT;
    }
    TextureImageUsagePlan {
        attachment_usages,
        vk_usage_flags,
    }
}

/// Plan for `make_views` in `GrVkImage.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ImageViewsPlan {
    pub is_stencil_view: bool,
    pub create_framebuffer_view: bool,
    pub create_texture_view: bool,
}

#[inline]
pub const fn plan_image_views(attachment_usages: u8) -> ImageViewsPlan {
    let is_stencil = (attachment_usages & GR_ATTACHMENT_USAGE_STENCIL) != 0;
    let is_color = (attachment_usages & GR_ATTACHMENT_USAGE_COLOR) != 0;
    let is_texture = (attachment_usages & GR_ATTACHMENT_USAGE_TEXTURE) != 0;
    ImageViewsPlan {
        is_stencil_view: is_stencil,
        create_framebuffer_view: is_stencil || is_color,
        create_texture_view: is_texture,
    }
}

/// Returns `VkImageAspectFlags` for `GrVkImageView::Make` (`kColor_Type == 0`, `kStencil_Type == 1`).
#[inline]
pub const fn image_view_aspect_mask(is_stencil_type: bool) -> u32 {
    if is_stencil_type {
        VK_IMAGE_ASPECT_STENCIL_BIT
    } else {
        VK_IMAGE_ASPECT_COLOR_BIT
    }
}

/// Plan for `GrVkImage::InitImageInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct InitImageInfoPlan {
    pub valid: bool,
    pub initial_layout: u32,
    pub vk_samples: u32,
    pub create_flags: u32,
    pub use_lazy_allocation: bool,
    pub is_protected_result: bool,
}

#[inline]
pub const fn plan_init_image_info(
    width: u32,
    height: u32,
    samples: u32,
    image_tiling: u32,
    usage_flags: u32,
    desc_is_protected: bool,
    gpu_protected_context: bool,
    caps_supports_protected_content: bool,
) -> InitImageInfoPlan {
    let invalid = InitImageInfoPlan {
        valid: false,
        initial_layout: VK_IMAGE_LAYOUT_UNDEFINED,
        vk_samples: 0,
        create_flags: 0,
        use_lazy_allocation: false,
        is_protected_result: false,
    };
    if width == 0 || height == 0 {
        return invalid;
    }
    if desc_is_protected && !caps_supports_protected_content {
        return invalid;
    }
    let vk_samples = match sample_count_to_vk_sample_count(samples) {
        Some(s) => s,
        None => return invalid,
    };
    let is_linear = image_tiling == VK_IMAGE_TILING_LINEAR;
    let initial_layout = if is_linear {
        VK_IMAGE_LAYOUT_PREINITIALIZED
    } else {
        VK_IMAGE_LAYOUT_UNDEFINED
    };
    let create_flags = if desc_is_protected || gpu_protected_context {
        VK_IMAGE_CREATE_PROTECTED_BIT
    } else {
        0
    };
    let use_lazy_allocation = (usage_flags & VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT) != 0;
    let is_protected_result = (create_flags & VK_IMAGE_CREATE_PROTECTED_BIT) != 0;

    InitImageInfoPlan {
        valid: true,
        initial_layout,
        vk_samples,
        create_flags,
        use_lazy_allocation,
        is_protected_result,
    }
}

// ============================================================================
// Image layout, stage, access mask, aspect, and barrier transition solver
// ============================================================================

/// Maps `VkImageLayout` to `VkPipelineStageFlags`, matching `GrVkImage::LayoutToPipelineSrcStageFlags`.
#[inline]
pub const fn layout_to_pipeline_src_stage_flags(layout: u32) -> u32 {
    match layout {
        VK_IMAGE_LAYOUT_GENERAL => VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
        VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL | VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL => {
            VK_PIPELINE_STAGE_TRANSFER_BIT
        }
        VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL => VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
        VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL
        | VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL => {
            VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT
        }
        VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL => VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
        VK_IMAGE_LAYOUT_PREINITIALIZED => VK_PIPELINE_STAGE_HOST_BIT,
        VK_IMAGE_LAYOUT_PRESENT_SRC_KHR => VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
        _ => VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
    }
}

/// Maps `VkImageLayout` to `VkAccessFlags`, matching `GrVkImage::LayoutToSrcAccessMask`.
#[inline]
pub const fn layout_to_src_access_mask(layout: u32) -> u32 {
    match layout {
        VK_IMAGE_LAYOUT_GENERAL => {
            VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_TRANSFER_WRITE_BIT
        }
        VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL => VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
        VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL => {
            VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
        }
        VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL => VK_ACCESS_TRANSFER_WRITE_BIT,
        _ => 0,
    }
}

/// Maps `VkFormat` to `VkImageAspectFlags`, matching `vk_format_to_aspect_flags`.
#[inline]
pub const fn vk_format_to_aspect_flags(vk_format: u32) -> u32 {
    match vk_format {
        VK_FORMAT_S8_UINT => VK_IMAGE_ASPECT_STENCIL_BIT,
        VK_FORMAT_D24_UNORM_S8_UINT | VK_FORMAT_D32_SFLOAT_S8_UINT => {
            VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT
        }
        _ => VK_IMAGE_ASPECT_COLOR_BIT,
    }
}

/// Result of solving a `GrVkImage::setImageLayoutAndQueueIndex` barrier transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ImageLayoutTransitionPlan {
    pub emit_barrier: bool,
    pub src_access_mask: u32,
    pub src_stage_mask: u32,
    pub aspect_flags: u32,
    pub src_queue_family: u32,
    pub dst_queue_family: u32,
}

/// Solves queue-family normalization, read-only no-op elision, and barrier masks for
/// `GrVkImage::setImageLayoutAndQueueIndex`.
#[inline]
pub const fn solve_image_layout_transition(
    sharing_mode: u32,
    gpu_queue_index: u32,
    current_layout: u32,
    new_layout: u32,
    mut current_queue_index: u32,
    mut new_queue_family_index: u32,
    vk_format: u32,
) -> ImageLayoutTransitionPlan {
    if sharing_mode == VK_SHARING_MODE_EXCLUSIVE {
        if new_queue_family_index == VK_QUEUE_FAMILY_IGNORED {
            new_queue_family_index = gpu_queue_index;
        }
        if current_queue_index == VK_QUEUE_FAMILY_IGNORED {
            current_queue_index = gpu_queue_index;
        }
    }

    let is_read_only_layout = current_layout == VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL
        || current_layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL
        || current_layout == VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;

    if new_layout == current_layout
        && current_queue_index == new_queue_family_index
        && is_read_only_layout
    {
        return ImageLayoutTransitionPlan {
            emit_barrier: false,
            src_access_mask: 0,
            src_stage_mask: 0,
            aspect_flags: 0,
            src_queue_family: current_queue_index,
            dst_queue_family: new_queue_family_index,
        };
    }

    ImageLayoutTransitionPlan {
        emit_barrier: true,
        src_access_mask: layout_to_src_access_mask(current_layout),
        src_stage_mask: layout_to_pipeline_src_stage_flags(current_layout),
        aspect_flags: vk_format_to_aspect_flags(vk_format),
        src_queue_family: current_queue_index,
        dst_queue_family: new_queue_family_index,
    }
}

/// Computes target layout for `GrVkImage::prepareForPresent`.
#[inline]
pub const fn prepare_for_present_layout(
    current_layout: u32,
    initial_queue_family: u32,
    supports_swapchain: bool,
) -> u32 {
    if initial_queue_family != VK_QUEUE_FAMILY_EXTERNAL
        && initial_queue_family != VK_QUEUE_FAMILY_FOREIGN_EXT
        && supports_swapchain
    {
        VK_IMAGE_LAYOUT_PRESENT_SRC_KHR
    } else {
        current_layout
    }
}

// ============================================================================
// GrVkRenderTarget & GrVkTextureRenderTarget planning
// ============================================================================

/// Encodes render pass features into the 0..31 framebuffer cache slot index,
/// matching `renderpass_features_to_index` in `GrVkRenderTarget.cpp`.
#[inline]
pub const fn renderpass_features_to_index(
    has_resolve: bool,
    has_stencil: bool,
    self_dep_flags: u32,
    load_from_resolve: LoadFromResolve,
) -> usize {
    let mut index = 0usize;
    if has_resolve {
        index += 1;
    }
    if has_stencil {
        index += 2;
    }
    if (self_dep_flags & SELF_DEP_FOR_INPUT_ATTACHMENT) != 0 {
        index += 4;
    }
    if (self_dep_flags & SELF_DEP_FOR_NON_COHERENT_ADV_BLEND) != 0 {
        index += 8;
    }
    if matches!(load_from_resolve, LoadFromResolve::Load) {
        index += 16;
    }
    index
}

/// Validates sample counts for `GrVkRenderTarget::MakeWrappedRenderTarget`.
#[inline]
pub const fn wrapped_rt_sample_count_valid(requested_sample_cnt: i32, wrapped_sample_cnt: i32) -> bool {
    requested_sample_cnt == wrapped_sample_cnt || wrapped_sample_cnt == 1
}

/// Evaluates `GrVkRenderTarget::canAttemptStencilAttachment`.
#[inline]
pub const fn can_attempt_stencil_attachment(
    use_msaa_surface: bool,
    rt_num_samples: i32,
    supports_discardable_msaa_for_dmsaa: bool,
    color_supports_input_attachment: bool,
    wraps_secondary_cb: bool,
) -> bool {
    if !use_msaa_surface && rt_num_samples > 1 {
        return false;
    }
    let valid_msaa = if use_msaa_surface {
        rt_num_samples > 1
            || (supports_discardable_msaa_for_dmsaa && color_supports_input_attachment)
    } else {
        true
    };
    valid_msaa && !wraps_secondary_cb
}

/// Builds `(AttachmentsDescriptor, AttachmentFlags)` matching
/// `GrVkRenderTarget::getAttachmentsDescriptor` and `ReconstructAttachmentsDescriptor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct BuiltAttachmentsDescriptor {
    pub desc: AttachmentsDescriptor,
    pub flags: u32,
}

#[inline]
pub const fn build_attachments_descriptor(
    color_format: u32,
    color_samples: i32,
    with_resolve: bool,
    with_stencil: bool,
    stencil_format: u32,
    stencil_samples: i32,
) -> BuiltAttachmentsDescriptor {
    let mut desc = AttachmentsDescriptor::new();
    desc.color = AttachmentDesc::new(color_format, color_samples);
    let mut flags = ATTACHMENT_FLAG_COLOR;
    let mut count = 1u32;

    if with_resolve {
        desc.resolve = AttachmentDesc::new(color_format, 1);
        flags |= ATTACHMENT_FLAG_RESOLVE;
        count += 1;
    }

    if with_stencil {
        desc.stencil = AttachmentDesc::new(stencil_format, stencil_samples);
        flags |= ATTACHMENT_FLAG_STENCIL;
        count += 1;
    }

    desc.attachment_count = count;
    BuiltAttachmentsDescriptor { desc, flags }
}

/// Returns `GrAttachment::UsageFlags` for `GrVkTextureRenderTarget::MakeWrappedTextureRenderTarget`.
#[inline]
pub const fn wrapped_texture_rt_usage_flags(vk_image_usage_flags: u32) -> u8 {
    let mut flags = GR_ATTACHMENT_USAGE_TEXTURE;
    if (vk_image_usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) != 0 {
        flags |= GR_ATTACHMENT_USAGE_COLOR;
    }
    flags
}

/// Computes `GrVkImage` default tiling constant helper for tests.
pub const VK_IMAGE_TILING_DEFAULT: u32 = VK_IMAGE_TILING_OPTIMAL;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vk_constants::VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT;
    use skia_rs_gpu_vk_shared::vk_types::VK_FORMAT_R8G8B8A8_UNORM;

    #[test]
    fn image_usage_and_view_planning() {
        assert_eq!(
            stencil_image_usage_flags(),
            VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT
        );
        assert_eq!(
            msaa_image_usage_flags(true),
            VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT
        );
        assert_eq!(
            msaa_image_usage_flags(false),
            VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
                | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
                | VK_IMAGE_USAGE_TRANSFER_DST_BIT
        );

        let tex_rt = texture_image_usage_plan(true);
        assert_eq!(
            tex_rt.attachment_usages,
            GR_ATTACHMENT_USAGE_TEXTURE | GR_ATTACHMENT_USAGE_COLOR
        );
        assert_ne!(tex_rt.vk_usage_flags & VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT, 0);

        let views = plan_image_views(tex_rt.attachment_usages);
        assert!(!views.is_stencil_view);
        assert!(views.create_framebuffer_view);
        assert!(views.create_texture_view);
        assert_eq!(image_view_aspect_mask(true), VK_IMAGE_ASPECT_STENCIL_BIT);
        assert_eq!(image_view_aspect_mask(false), VK_IMAGE_ASPECT_COLOR_BIT);
    }

    #[test]
    fn init_image_info_validation() {
        assert!(!plan_init_image_info(0, 16, 1, 0, 0, false, false, false).valid);
        assert!(!plan_init_image_info(16, 16, 3, 0, 0, false, false, false).valid);
        assert!(!plan_init_image_info(16, 16, 1, 0, 0, true, false, false).valid);

        let p = plan_init_image_info(
            64,
            64,
            4,
            VK_IMAGE_TILING_OPTIMAL,
            VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT,
            true,
            false,
            true,
        );
        assert!(p.valid);
        assert_eq!(p.initial_layout, VK_IMAGE_LAYOUT_UNDEFINED);
        assert_eq!(p.vk_samples, 4);
        assert_eq!(p.create_flags, VK_IMAGE_CREATE_PROTECTED_BIT);
        assert!(p.use_lazy_allocation);
        assert!(p.is_protected_result);

        let lin = plan_init_image_info(64, 64, 1, VK_IMAGE_TILING_LINEAR, 0, false, false, false);
        assert!(lin.valid);
        assert_eq!(lin.initial_layout, VK_IMAGE_LAYOUT_PREINITIALIZED);
    }

    #[test]
    fn layout_stage_access_and_barrier_solver() {
        assert_eq!(
            layout_to_pipeline_src_stage_flags(VK_IMAGE_LAYOUT_UNDEFINED),
            VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT
        );
        assert_eq!(
            layout_to_pipeline_src_stage_flags(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL),
            VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT
        );
        assert_eq!(
            layout_to_src_access_mask(VK_IMAGE_LAYOUT_GENERAL),
            VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_TRANSFER_WRITE_BIT
        );
        assert_eq!(
            layout_to_src_access_mask(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL),
            0
        );
        assert_eq!(
            vk_format_to_aspect_flags(VK_FORMAT_D24_UNORM_S8_UINT),
            VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT
        );
        assert_eq!(
            vk_format_to_aspect_flags(VK_FORMAT_S8_UINT),
            VK_IMAGE_ASPECT_STENCIL_BIT
        );
        assert_eq!(
            vk_format_to_aspect_flags(VK_FORMAT_R8G8B8A8_UNORM),
            VK_IMAGE_ASPECT_COLOR_BIT
        );

        // Read-only same layout & same queue -> elide barrier
        let noop = solve_image_layout_transition(
            VK_SHARING_MODE_EXCLUSIVE,
            2,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            VK_QUEUE_FAMILY_IGNORED,
            VK_QUEUE_FAMILY_IGNORED,
            VK_FORMAT_R8G8B8A8_UNORM,
        );
        assert!(!noop.emit_barrier);
        assert_eq!(noop.src_queue_family, 2);
        assert_eq!(noop.dst_queue_family, 2);

        // Queue family transfer even with read-only layout -> emit barrier
        let qxfer = solve_image_layout_transition(
            VK_SHARING_MODE_EXCLUSIVE,
            2,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            2,
            VK_QUEUE_FAMILY_EXTERNAL,
            VK_FORMAT_R8G8B8A8_UNORM,
        );
        assert!(qxfer.emit_barrier);
        assert_eq!(qxfer.dst_queue_family, VK_QUEUE_FAMILY_EXTERNAL);

        assert_eq!(
            prepare_for_present_layout(VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, 0, true),
            VK_IMAGE_LAYOUT_PRESENT_SRC_KHR
        );
        assert_eq!(
            prepare_for_present_layout(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_QUEUE_FAMILY_EXTERNAL,
                true
            ),
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL
        );
        assert_ne!(VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT, VK_IMAGE_TILING_DEFAULT);
    }

    #[test]
    fn renderpass_index_and_attachments_descriptor() {
        assert_eq!(
            renderpass_features_to_index(
                true,
                true,
                SELF_DEP_FOR_INPUT_ATTACHMENT | SELF_DEP_FOR_NON_COHERENT_ADV_BLEND,
                LoadFromResolve::Load
            ),
            31
        );
        assert_eq!(renderpass_features_to_index(false, false, 0, LoadFromResolve::No), 0);

        let built = build_attachments_descriptor(
            VK_FORMAT_R8G8B8A8_UNORM,
            4,
            true,
            true,
            VK_FORMAT_S8_UINT,
            4,
        );
        assert_eq!(built.desc.attachment_count, 3);
        assert_eq!(
            built.flags,
            ATTACHMENT_FLAG_COLOR | ATTACHMENT_FLAG_RESOLVE | ATTACHMENT_FLAG_STENCIL
        );
        assert_eq!(built.desc.resolve.samples, 1);
        assert_eq!(built.desc.stencil.format, VK_FORMAT_S8_UINT);
    }
}
