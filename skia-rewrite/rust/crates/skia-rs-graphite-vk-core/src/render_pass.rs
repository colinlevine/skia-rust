//! Safe Rust port of `src/gpu/graphite/vk/VulkanRenderPass.cpp` and
//! `src/gpu/graphite/vk/VulkanFramebuffer.cpp`:
//! - `VulkanRenderPass::GetRenderPassKey` & `ExtractRenderPassDesc`
//! - Full render pass attachment, subpass, and dependency descriptor planning (v1 & v2 MSRTSS)
//! - `VulkanFramebuffer::compatible` & attachment dimension validation

use skia_rs_graphite_core::texture_format::TextureFormat;
use skia_rs_graphite_core::types::SampleCount;

use crate::utils::{
    get_vk_image_aspect_flags, make_pipeline_compatible_render_pass,
    render_pass_desc_will_implicitly_load_msaa, render_pass_desc_will_load_msaa_from_resolve,
    texture_format_to_vk_format, AttachmentDescInfo, RenderPassCoreDesc,
};
use crate::vk_constants::*;

const K_NUM_SAMPLE_KEY_BITS: u32 = 3;
const K_COLOR_FORMAT_OFFSET: u32 = 0;
const K_DEPTH_STENCIL_FORMAT_OFFSET: u32 = K_COLOR_FORMAT_OFFSET + 8;
const K_SAMPLE_COUNT_OFFSET: u32 = K_DEPTH_STENCIL_FORMAT_OFFSET + 8;
const K_COLOR_LOAD_OP_OFFSET: u32 = K_SAMPLE_COUNT_OFFSET + K_NUM_SAMPLE_KEY_BITS;
const K_COLOR_STORE_OP_OFFSET: u32 = K_COLOR_LOAD_OP_OFFSET + 2;
const K_RESOLVE_LOAD_OP_OFFSET: u32 = K_COLOR_STORE_OP_OFFSET + 1;
const K_RESOLVE_STORE_OP_OFFSET: u32 = K_RESOLVE_LOAD_OP_OFFSET + 2;
const K_MSRTT_OFFSET: u32 = K_RESOLVE_STORE_OP_OFFSET + 1;

const K_FORMAT_MASK: u32 = 0xFF;
const K_SAMPLE_COUNT_MASK: u32 = 0x7;
const K_LOAD_OP_MASK: u32 = 0x3;
const K_STORE_OP_MASK: u32 = 0x1;
const K_MSRTT_MASK: u32 = 0x1;

/// Exact port of `VulkanRenderPass::GetRenderPassKey`.
#[inline]
pub const fn get_render_pass_key(
    original_desc: &RenderPassCoreDesc,
    compatible_for_pipeline_key: bool,
) -> u32 {
    let desc = if compatible_for_pipeline_key {
        make_pipeline_compatible_render_pass(original_desc)
    } else {
        *original_desc
    };

    let is_msrtss = render_pass_desc_will_implicitly_load_msaa(&desc);
    let sample_count = match SampleCount::from_u8(desc.sample_count) {
        Some(s) => s,
        None => SampleCount::K1,
    };

    ((desc.color.format as u32) << K_COLOR_FORMAT_OFFSET)
        | ((desc.depth_stencil.format as u32) << K_DEPTH_STENCIL_FORMAT_OFFSET)
        | (sample_count.to_key() << K_SAMPLE_COUNT_OFFSET)
        | ((desc.color.load_op as u32) << K_COLOR_LOAD_OP_OFFSET)
        | ((desc.color.store_op as u32) << K_COLOR_STORE_OP_OFFSET)
        | ((desc.resolve.load_op as u32) << K_RESOLVE_LOAD_OP_OFFSET)
        | ((desc.resolve.store_op as u32) << K_RESOLVE_STORE_OP_OFFSET)
        | ((is_msrtss as u32) << K_MSRTT_OFFSET)
}

/// Exact port of `VulkanRenderPass::ExtractRenderPassDesc`.
#[inline]
pub const fn extract_render_pass_desc(
    key: u32,
    write_swizzle_key: u16,
    dst_read_strategy: u8,
) -> RenderPassCoreDesc {
    let color_format = ((key >> K_COLOR_FORMAT_OFFSET) & K_FORMAT_MASK) as u8;
    let depth_stencil_format = ((key >> K_DEPTH_STENCIL_FORMAT_OFFSET) & K_FORMAT_MASK) as u8;
    let sample_count = match SampleCount::from_key((key >> K_SAMPLE_COUNT_OFFSET) & K_SAMPLE_COUNT_MASK) {
        Some(s) => s,
        None => SampleCount::K1,
    };
    let color_load_op = ((key >> K_COLOR_LOAD_OP_OFFSET) & K_LOAD_OP_MASK) as u8;
    let color_store_op = ((key >> K_COLOR_STORE_OP_OFFSET) & K_STORE_OP_MASK) as u8;
    let resolve_load_op = ((key >> K_RESOLVE_LOAD_OP_OFFSET) & K_LOAD_OP_MASK) as u8;
    let resolve_store_op = ((key >> K_RESOLVE_STORE_OP_OFFSET) & K_STORE_OP_MASK) as u8;
    let is_msrtss = ((key >> K_MSRTT_OFFSET) & K_MSRTT_MASK) != 0;

    let attachment_samples = if is_msrtss {
        SampleCount::K1
    } else {
        sample_count
    };

    let resolve = if (attachment_samples as u8) > (SampleCount::K1 as u8) && !is_msrtss {
        AttachmentDescInfo {
            format: color_format,
            load_op: resolve_load_op,
            store_op: resolve_store_op,
            sample_count: SampleCount::K1 as u8,
        }
    } else {
        AttachmentDescInfo {
            format: TextureFormat::Unsupported as u8,
            load_op: LoadOp::Discard as u8,
            store_op: StoreOp::Discard as u8,
            sample_count: SampleCount::K1 as u8,
        }
    };

    RenderPassCoreDesc {
        color: AttachmentDescInfo {
            format: color_format,
            load_op: color_load_op,
            store_op: color_store_op,
            sample_count: attachment_samples as u8,
        },
        resolve,
        depth_stencil: AttachmentDescInfo {
            format: depth_stencil_format,
            load_op: LoadOp::Clear as u8,
            store_op: StoreOp::Discard as u8,
            sample_count: sample_count as u8,
        },
        sample_count: sample_count as u8,
        write_swizzle_key,
        dst_read_strategy,
    }
}

/// Planned Vulkan attachment description (applies to both v1 `VkAttachmentDescription` and v2
/// `VkAttachmentDescription2`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VkAttachmentDescPlan {
    pub format: u32,
    pub samples: u32,
    pub load_op: u32,
    pub store_op: u32,
    pub stencil_load_op: u32,
    pub stencil_store_op: u32,
    pub initial_layout: u32,
    pub final_layout: u32,
}

/// Planned Vulkan attachment reference (applies to both v1 and v2).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VkAttachmentRefPlan {
    pub attachment: u32,
    pub layout: u32,
    pub aspect_mask: u32,
}

/// Planned Vulkan subpass dependency (applies to both v1 and v2).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VkSubpassDependencyPlan {
    pub src_subpass: u32,
    pub dst_subpass: u32,
    pub src_stage_mask: u32,
    pub dst_stage_mask: u32,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
    pub dependency_flags: u32,
}

/// Complete Vulkan render pass plan matching `VulkanRenderPass::Make`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VulkanRenderPassPlan {
    pub use_render_pass_2: bool,
    pub need_load_msaa_from_resolve: bool,
    pub msrtss_rasterization_samples: u32,
    pub subpass_flags: u32,
    pub ds_resolve_depth_mode: u32,
    pub ds_resolve_stencil_mode: u32,

    pub attachment_count: u32,
    pub attachments: [VkAttachmentDescPlan; 3],

    pub color_ref: VkAttachmentRefPlan,
    pub resolve_ref: VkAttachmentRefPlan,
    pub resolve_load_input_ref: VkAttachmentRefPlan,
    pub depth_stencil_ref: VkAttachmentRefPlan,

    pub dependency_count: u32,
    pub dependencies: [VkSubpassDependencyPlan; 2],
}

#[inline]
const fn setup_attachment_desc(desc: AttachmentDescInfo, is_color: bool) -> VkAttachmentDescPlan {
    let vk_load_op = desc.load_op as u32;
    let vk_store_op = desc.store_op as u32;
    let (initial_layout, final_layout, stencil_load_op, stencil_store_op) = if is_color {
        (
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            VK_ATTACHMENT_LOAD_OP_DONT_CARE,
            VK_ATTACHMENT_STORE_OP_DONT_CARE,
        )
    } else {
        (
            VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
            VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
            vk_load_op,
            vk_store_op,
        )
    };

    VkAttachmentDescPlan {
        format: texture_format_to_vk_format(desc.texture_format()),
        samples: desc.sample_count as u32,
        load_op: vk_load_op,
        store_op: vk_store_op,
        stencil_load_op,
        stencil_store_op,
        initial_layout,
        final_layout,
    }
}

/// Exact port of `VulkanRenderPass::Make` descriptor planning (both v1 and v2/MSRTSS paths).
pub const fn plan_vulkan_render_pass(
    desc: &RenderPassCoreDesc,
    supports_rasterization_order_color_attachment_access: bool,
    blend_equation_support: BlendEquationSupport,
) -> VulkanRenderPassPlan {
    let need_load_msaa_from_resolve = render_pass_desc_will_load_msaa_from_resolve(desc);
    let is_msrtss = render_pass_desc_will_implicitly_load_msaa(desc);

    let mut attachments = [VkAttachmentDescPlan {
        format: 0,
        samples: 0,
        load_op: 0,
        store_op: 0,
        stencil_load_op: 0,
        stencil_store_op: 0,
        initial_layout: 0,
        final_layout: 0,
    }; 3];
    let mut attachment_count = 0usize;

    // Color attachment
    let color_ref = VkAttachmentRefPlan {
        attachment: attachment_count as u32,
        layout: VK_IMAGE_LAYOUT_GENERAL,
        aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
    };
    attachments[attachment_count] = setup_attachment_desc(desc.color, true);
    attachment_count += 1;

    // Resolve attachment (unused for MSRTSS)
    let mut resolve_ref = VkAttachmentRefPlan {
        attachment: VK_ATTACHMENT_UNUSED,
        layout: 0,
        aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
    };
    let mut resolve_load_input_ref = VkAttachmentRefPlan {
        attachment: VK_ATTACHMENT_UNUSED,
        layout: 0,
        aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
    };
    if desc.resolve.format != TextureFormat::Unsupported as u8 {
        resolve_ref.attachment = attachment_count as u32;
        resolve_ref.layout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        if need_load_msaa_from_resolve && !is_msrtss {
            resolve_load_input_ref.attachment = resolve_ref.attachment;
            resolve_load_input_ref.layout = VK_IMAGE_LAYOUT_GENERAL;
        }
        attachments[attachment_count] = setup_attachment_desc(desc.resolve, true);
        attachment_count += 1;
    }

    // Depth/stencil attachment
    let mut depth_stencil_ref = VkAttachmentRefPlan {
        attachment: VK_ATTACHMENT_UNUSED,
        layout: 0,
        aspect_mask: get_vk_image_aspect_flags(desc.depth_stencil.texture_format()),
    };
    if desc.depth_stencil.format != TextureFormat::Unsupported as u8 {
        depth_stencil_ref.attachment = attachment_count as u32;
        depth_stencil_ref.layout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
        attachments[attachment_count] = setup_attachment_desc(desc.depth_stencil, false);
        attachment_count += 1;
    }

    // Subpass dependencies
    let effective_load_subpass = need_load_msaa_from_resolve && !is_msrtss;
    let main_subpass_idx: u32 = if effective_load_subpass { 1 } else { 0 };
    let has_non_coherent_advanced_blend =
        matches!(blend_equation_support, BlendEquationSupport::AdvancedNoncoherent);

    let mut dependencies = [VkSubpassDependencyPlan {
        src_subpass: 0,
        dst_subpass: 0,
        src_stage_mask: 0,
        dst_stage_mask: 0,
        src_access_mask: 0,
        dst_access_mask: 0,
        dependency_flags: 0,
    }; 2];
    let mut dependency_count = 0usize;

    if !supports_rasterization_order_color_attachment_access || has_non_coherent_advanced_blend {
        let mut dst_stage_mask = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
        let mut dst_access_mask = 0u32;
        if !supports_rasterization_order_color_attachment_access {
            dst_stage_mask |= VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
            dst_access_mask |= VK_ACCESS_INPUT_ATTACHMENT_READ_BIT;
        }
        if has_non_coherent_advanced_blend {
            dst_access_mask |= VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT;
        }
        dependencies[dependency_count] = VkSubpassDependencyPlan {
            src_subpass: main_subpass_idx,
            dst_subpass: main_subpass_idx,
            src_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            dst_stage_mask,
            src_access_mask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            dst_access_mask,
            dependency_flags: VK_DEPENDENCY_BY_REGION_BIT,
        };
        dependency_count += 1;
    }

    if effective_load_subpass {
        dependencies[dependency_count] = VkSubpassDependencyPlan {
            src_subpass: 0,
            dst_subpass: main_subpass_idx,
            src_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            dst_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
            src_access_mask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            dst_access_mask: VK_ACCESS_COLOR_ATTACHMENT_READ_BIT
                | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            dependency_flags: VK_DEPENDENCY_BY_REGION_BIT,
        };
        dependency_count += 1;
    }

    // Note: In upstream VulkanRenderPass.cpp, the v1 path (`populate_subpass_descs`) sets
    // VK_SUBPASS_DESCRIPTION_RASTERIZATION_ORDER_ATTACHMENT_COLOR_ACCESS_BIT_EXT on all subpasses
    // when supportsRasterizationOrderColorAttachmentAccess() is true, whereas the v2/MSRTSS path
    // only calls `populate_main_subpass_desc` (leaving flags = 0). Preserve exact upstream behavior.
    let subpass_flags = if !is_msrtss && supports_rasterization_order_color_attachment_access {
        VK_SUBPASS_DESCRIPTION_RASTERIZATION_ORDER_ATTACHMENT_COLOR_ACCESS_BIT_EXT
    } else {
        0
    };

    VulkanRenderPassPlan {
        use_render_pass_2: is_msrtss,
        need_load_msaa_from_resolve: effective_load_subpass,
        msrtss_rasterization_samples: if is_msrtss {
            desc.sample_count as u32
        } else {
            0
        },
        subpass_flags,
        ds_resolve_depth_mode: if is_msrtss {
            VK_RESOLVE_MODE_SAMPLE_ZERO_BIT
        } else {
            0
        },
        ds_resolve_stencil_mode: if is_msrtss {
            VK_RESOLVE_MODE_SAMPLE_ZERO_BIT
        } else {
            0
        },
        attachment_count: attachment_count as u32,
        attachments,
        color_ref,
        resolve_ref,
        resolve_load_input_ref,
        depth_stencil_ref,
        dependency_count: dependency_count as u32,
        dependencies,
    }
}

/// Exact port of `VulkanFramebuffer::compatible`.
#[inline]
pub const fn framebuffer_is_compatible(
    stored_load_msaa_from_resolve: bool,
    desc: &RenderPassCoreDesc,
    has_stored_msaa: bool,
    stored_msaa_uid: u32,
    has_query_msaa: bool,
    query_msaa_uid: u32,
    has_stored_ds: bool,
    stored_ds_uid: u32,
    has_query_ds: bool,
    query_ds_uid: u32,
) -> bool {
    let query_load_msaa = render_pass_desc_will_load_msaa_from_resolve(desc);
    let msaa_compat = match (has_query_msaa, has_stored_msaa) {
        (true, true) => query_msaa_uid == stored_msaa_uid,
        (false, false) => true,
        _ => false,
    };
    let ds_compat = match (has_query_ds, has_stored_ds) {
        (true, true) => query_ds_uid == stored_ds_uid,
        (false, false) => true,
        _ => false,
    };
    stored_load_msaa_from_resolve == query_load_msaa && msaa_compat && ds_compat
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_pass_key_roundtrip_single_sample() {
        let rp = RenderPassCoreDesc {
            color: AttachmentDescInfo::new(
                TextureFormat::RGBA8,
                LoadOp::Clear,
                StoreOp::Store,
                SampleCount::K1,
            ),
            resolve: AttachmentDescInfo::new(
                TextureFormat::Unsupported,
                LoadOp::Discard,
                StoreOp::Discard,
                SampleCount::K1,
            ),
            depth_stencil: AttachmentDescInfo::new(
                TextureFormat::D24S8,
                LoadOp::Clear,
                StoreOp::Discard,
                SampleCount::K1,
            ),
            sample_count: SampleCount::K1 as u8,
            write_swizzle_key: 0x1234,
            dst_read_strategy: 3,
        };
        let key = get_render_pass_key(&rp, false);
        let decoded = extract_render_pass_desc(key, 0x1234, 3);
        assert_eq!(decoded, rp);
    }

    #[test]
    fn test_render_pass_key_roundtrip_msaa_with_resolve() {
        let rp = RenderPassCoreDesc {
            color: AttachmentDescInfo::new(
                TextureFormat::BGRA8,
                LoadOp::Discard,
                StoreOp::Discard,
                SampleCount::K4,
            ),
            resolve: AttachmentDescInfo::new(
                TextureFormat::BGRA8,
                LoadOp::Load,
                StoreOp::Store,
                SampleCount::K1,
            ),
            depth_stencil: AttachmentDescInfo::new(
                TextureFormat::D32FS8,
                LoadOp::Clear,
                StoreOp::Discard,
                SampleCount::K4,
            ),
            sample_count: SampleCount::K4 as u8,
            write_swizzle_key: 0x0042,
            dst_read_strategy: 3,
        };
        let key = get_render_pass_key(&rp, false);
        let decoded = extract_render_pass_desc(key, 0x0042, 3);
        assert_eq!(decoded, rp);

        // Compatible key preserves load-from-resolve semantics.
        let compat_key = get_render_pass_key(&rp, true);
        let compat_decoded = extract_render_pass_desc(compat_key, 0x0042, 3);
        assert!(render_pass_desc_will_load_msaa_from_resolve(&compat_decoded));
    }

    #[test]
    fn test_render_pass_key_roundtrip_msrtss() {
        let rp = RenderPassCoreDesc {
            color: AttachmentDescInfo::new(
                TextureFormat::RGBA8,
                LoadOp::Load,
                StoreOp::Store,
                SampleCount::K1,
            ),
            resolve: AttachmentDescInfo::new(
                TextureFormat::Unsupported,
                LoadOp::Discard,
                StoreOp::Discard,
                SampleCount::K1,
            ),
            depth_stencil: AttachmentDescInfo::new(
                TextureFormat::D16,
                LoadOp::Clear,
                StoreOp::Discard,
                SampleCount::K4,
            ),
            sample_count: SampleCount::K4 as u8,
            write_swizzle_key: 0,
            dst_read_strategy: 3,
        };
        assert!(render_pass_desc_will_implicitly_load_msaa(&rp));
        let key = get_render_pass_key(&rp, false);
        let decoded = extract_render_pass_desc(key, 0, 3);
        assert_eq!(decoded, rp);

        let plan = plan_vulkan_render_pass(&rp, false, BlendEquationSupport::Basic);
        assert!(plan.use_render_pass_2);
        assert_eq!(plan.msrtss_rasterization_samples, VK_SAMPLE_COUNT_4_BIT);
        assert_eq!(plan.attachment_count, 2);
        assert_eq!(plan.resolve_ref.attachment, VK_ATTACHMENT_UNUSED);
        assert_eq!(plan.depth_stencil_ref.attachment, 1);
        assert_eq!(plan.depth_stencil_ref.aspect_mask, VK_IMAGE_ASPECT_DEPTH_BIT);
        assert_eq!(plan.dependency_count, 1);
        assert_eq!(plan.ds_resolve_depth_mode, VK_RESOLVE_MODE_SAMPLE_ZERO_BIT);
    }

    #[test]
    fn test_render_pass_plan_load_from_resolve_and_roaa() {
        let rp = RenderPassCoreDesc {
            color: AttachmentDescInfo::new(
                TextureFormat::RGBA8,
                LoadOp::Discard,
                StoreOp::Discard,
                SampleCount::K4,
            ),
            resolve: AttachmentDescInfo::new(
                TextureFormat::RGBA8,
                LoadOp::Load,
                StoreOp::Store,
                SampleCount::K1,
            ),
            depth_stencil: AttachmentDescInfo::new(
                TextureFormat::Unsupported,
                LoadOp::Clear,
                StoreOp::Discard,
                SampleCount::K4,
            ),
            sample_count: SampleCount::K4 as u8,
            write_swizzle_key: 0,
            dst_read_strategy: 3,
        };

        let plan_roaa = plan_vulkan_render_pass(&rp, true, BlendEquationSupport::Basic);
        assert!(!plan_roaa.use_render_pass_2);
        assert!(plan_roaa.need_load_msaa_from_resolve);
        assert_eq!(plan_roaa.attachment_count, 2);
        assert_eq!(plan_roaa.resolve_load_input_ref.attachment, 1);
        assert_eq!(plan_roaa.resolve_load_input_ref.layout, VK_IMAGE_LAYOUT_GENERAL);
        assert_eq!(
            plan_roaa.subpass_flags,
            VK_SUBPASS_DESCRIPTION_RASTERIZATION_ORDER_ATTACHMENT_COLOR_ACCESS_BIT_EXT
        );
        // Only the load-from-resolve dependency (no self-dependency since ROAA is supported and no noncoherent adv blend).
        assert_eq!(plan_roaa.dependency_count, 1);
        assert_eq!(plan_roaa.dependencies[0].src_subpass, 0);
        assert_eq!(plan_roaa.dependencies[0].dst_subpass, 1);

        // With noncoherent advanced blend, we get both self-dependency and load dependency.
        let plan_adv = plan_vulkan_render_pass(&rp, true, BlendEquationSupport::AdvancedNoncoherent);
        assert_eq!(plan_adv.dependency_count, 2);
        assert_eq!(plan_adv.dependencies[0].src_subpass, 1);
        assert_eq!(plan_adv.dependencies[0].dst_subpass, 1);
        assert_eq!(
            plan_adv.dependencies[0].dst_access_mask,
            VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT
        );
    }

    #[test]
    fn test_framebuffer_compatibility() {
        let rp = RenderPassCoreDesc {
            color: AttachmentDescInfo::new(
                TextureFormat::RGBA8,
                LoadOp::Discard,
                StoreOp::Discard,
                SampleCount::K4,
            ),
            resolve: AttachmentDescInfo::new(
                TextureFormat::RGBA8,
                LoadOp::Load,
                StoreOp::Store,
                SampleCount::K1,
            ),
            depth_stencil: AttachmentDescInfo::default(),
            sample_count: SampleCount::K4 as u8,
            write_swizzle_key: 0,
            dst_read_strategy: 3,
        };
        assert!(framebuffer_is_compatible(
            true, &rp, true, 10, true, 10, false, 0, false, 0
        ));
        assert!(!framebuffer_is_compatible(
            false, &rp, true, 10, true, 10, false, 0, false, 0
        ));
        assert!(!framebuffer_is_compatible(
            true, &rp, true, 10, true, 11, false, 0, false, 0
        ));
        assert!(!framebuffer_is_compatible(
            true, &rp, true, 10, false, 0, false, 0, false, 0
        ));
    }
}
