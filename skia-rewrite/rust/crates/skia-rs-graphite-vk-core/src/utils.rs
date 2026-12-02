//! Safe Rust port of `src/gpu/graphite/vk/VulkanGraphiteUtils.cpp`:
//! - `VkFormat` <-> `TextureFormat` bidirectional mapping
//! - `GetVkImageAspectFlags`
//! - `DsTypeEnumToVkDs`, `PipelineStageFlagsToVkShaderStageFlags`,
//!   `PipelineStageFlagsToVkPipelineStageFlags`
//! - `VkImageLayoutToPipelineSrcStageFlags`, `VkImageLayoutToSrcAccessMask`
//! - `CreateVulkanImageMemoryBarrier` decision & field construction
//! - `RenderPassDescWillLoadMSAAFromResolve`, `RenderPassDescWillImplicitlyLoadMSAA`,
//!   `MakePipelineCompatibleRenderPass`

use skia_rs_graphite_core::texture_format::TextureFormat;
use skia_rs_graphite_core::types::SampleCount;

use crate::vk_constants::*;

/// Lightweight attachment descriptor mirroring `skgpu::graphite::AttachmentDesc`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct AttachmentDescInfo {
    pub format: u8,
    pub load_op: u8,
    pub store_op: u8,
    pub sample_count: u8,
}

impl Default for AttachmentDescInfo {
    #[inline]
    fn default() -> Self {
        Self {
            format: TextureFormat::Unsupported as u8,
            load_op: LoadOp::Discard as u8,
            store_op: StoreOp::Discard as u8,
            sample_count: SampleCount::K1 as u8,
        }
    }
}

impl AttachmentDescInfo {
    #[inline]
    pub const fn new(
        format: TextureFormat,
        load_op: LoadOp,
        store_op: StoreOp,
        sample_count: SampleCount,
    ) -> Self {
        Self {
            format: format as u8,
            load_op: load_op as u8,
            store_op: store_op as u8,
            sample_count: sample_count as u8,
        }
    }

    #[inline]
    pub const fn texture_format(self) -> TextureFormat {
        match TextureFormat::from_u8(self.format) {
            Some(f) => f,
            None => TextureFormat::Unsupported,
        }
    }

    #[inline]
    pub const fn load_op_enum(self) -> LoadOp {
        match LoadOp::from_u8(self.load_op) {
            Some(op) => op,
            None => LoadOp::Discard,
        }
    }

    #[inline]
    pub const fn store_op_enum(self) -> StoreOp {
        match StoreOp::from_u8(self.store_op) {
            Some(op) => op,
            None => StoreOp::Discard,
        }
    }

    #[inline]
    pub const fn sample_count_enum(self) -> SampleCount {
        match SampleCount::from_u8(self.sample_count) {
            Some(s) => s,
            None => SampleCount::K1,
        }
    }
}

/// Core structural fields of `skgpu::graphite::RenderPassDesc` needed by Vulkan render-pass
/// planning, key encoding/decoding, and MSAA helpers.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct RenderPassCoreDesc {
    pub color: AttachmentDescInfo,
    pub resolve: AttachmentDescInfo,
    pub depth_stencil: AttachmentDescInfo,
    pub sample_count: u8,
    pub write_swizzle_key: u16,
    pub dst_read_strategy: u8,
}

/// Exact port of `VkFormatToTextureFormat`.
#[inline]
pub const fn vk_format_to_texture_format(vk_format: u32) -> TextureFormat {
    match vk_format {
        VK_FORMAT_R8_UNORM => TextureFormat::R8,
        VK_FORMAT_R16_UNORM => TextureFormat::R16,
        VK_FORMAT_R16_SFLOAT => TextureFormat::R16F,
        VK_FORMAT_R32_SFLOAT => TextureFormat::R32F,
        VK_FORMAT_R8G8_UNORM => TextureFormat::RG8,
        VK_FORMAT_R16G16_UNORM => TextureFormat::RG16,
        VK_FORMAT_R16G16_SFLOAT => TextureFormat::RG16F,
        VK_FORMAT_R32G32_SFLOAT => TextureFormat::RG32F,
        VK_FORMAT_R8G8B8_UNORM => TextureFormat::RGB8,
        VK_FORMAT_B8G8R8_UNORM => TextureFormat::BGR8,
        VK_FORMAT_R5G6B5_UNORM_PACK16 => TextureFormat::B5G6R5,
        VK_FORMAT_B5G6R5_UNORM_PACK16 => TextureFormat::R5G6B5,
        VK_FORMAT_R16G16B16_UNORM => TextureFormat::RGB16,
        VK_FORMAT_R16G16B16_SFLOAT => TextureFormat::RGB16F,
        VK_FORMAT_R32G32B32_SFLOAT => TextureFormat::RGB32F,
        VK_FORMAT_R8G8B8_SRGB => TextureFormat::RGB8sRGB,
        VK_FORMAT_R8G8B8A8_UNORM => TextureFormat::RGBA8,
        VK_FORMAT_R16G16B16A16_UNORM => TextureFormat::RGBA16,
        VK_FORMAT_R16G16B16A16_SFLOAT => TextureFormat::RGBA16F,
        VK_FORMAT_R32G32B32A32_SFLOAT => TextureFormat::RGBA32F,
        VK_FORMAT_A2B10G10R10_UNORM_PACK32 => TextureFormat::RGB10A2,
        VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16 => TextureFormat::RGBA10x6,
        VK_FORMAT_R8G8B8A8_SRGB => TextureFormat::RGBA8sRGB,
        VK_FORMAT_B8G8R8A8_UNORM => TextureFormat::BGRA8,
        VK_FORMAT_A2R10G10B10_UNORM_PACK32 => TextureFormat::BGR10A2,
        VK_FORMAT_B8G8R8A8_SRGB => TextureFormat::BGRA8sRGB,
        VK_FORMAT_R4G4B4A4_UNORM_PACK16 => TextureFormat::ABGR4,
        VK_FORMAT_B4G4R4A4_UNORM_PACK16 => TextureFormat::ARGB4,
        VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK => TextureFormat::RGB8ETC2,
        VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK => TextureFormat::RGB8ETC2sRGB,
        VK_FORMAT_BC1_RGB_UNORM_BLOCK => TextureFormat::RGB8BC1,
        VK_FORMAT_BC1_RGBA_UNORM_BLOCK => TextureFormat::RGBA8BC1,
        VK_FORMAT_BC1_RGBA_SRGB_BLOCK => TextureFormat::RGBA8BC1sRGB,
        VK_FORMAT_G8_B8R8_2PLANE_420_UNORM => TextureFormat::YUV8P2_420,
        VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM => TextureFormat::YUV8P3_420,
        VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16 => TextureFormat::YUV10x6P2_420,
        VK_FORMAT_G8_B8R8_2PLANE_422_UNORM => TextureFormat::YUV8P2_422,
        VK_FORMAT_G8_B8_R8_3PLANE_422_UNORM => TextureFormat::YUV8P3_422,
        VK_FORMAT_G10X6_B10X6R10X6_2PLANE_422_UNORM_3PACK16 => TextureFormat::YUV10x6P2_422,
        VK_FORMAT_G8_B8R8_2PLANE_444_UNORM => TextureFormat::YUV8P2_444,
        VK_FORMAT_G8_B8_R8_3PLANE_444_UNORM => TextureFormat::YUV8P3_444,
        VK_FORMAT_G10X6_B10X6R10X6_2PLANE_444_UNORM_3PACK16 => TextureFormat::YUV10x6P2_444,
        VK_FORMAT_S8_UINT => TextureFormat::S8,
        VK_FORMAT_D16_UNORM => TextureFormat::D16,
        VK_FORMAT_D32_SFLOAT => TextureFormat::D32F,
        VK_FORMAT_D24_UNORM_S8_UINT => TextureFormat::D24S8,
        VK_FORMAT_D32_SFLOAT_S8_UINT => TextureFormat::D32FS8,
        _ => TextureFormat::Unsupported,
    }
}

/// Exact port of `TextureFormatToVkFormat`.
#[inline]
pub const fn texture_format_to_vk_format(format: TextureFormat) -> u32 {
    match format {
        TextureFormat::R8 => VK_FORMAT_R8_UNORM,
        TextureFormat::R16 => VK_FORMAT_R16_UNORM,
        TextureFormat::R16F => VK_FORMAT_R16_SFLOAT,
        TextureFormat::R32F => VK_FORMAT_R32_SFLOAT,
        TextureFormat::RG8 => VK_FORMAT_R8G8_UNORM,
        TextureFormat::RG16 => VK_FORMAT_R16G16_UNORM,
        TextureFormat::RG16F => VK_FORMAT_R16G16_SFLOAT,
        TextureFormat::RG32F => VK_FORMAT_R32G32_SFLOAT,
        TextureFormat::RGB8 => VK_FORMAT_R8G8B8_UNORM,
        TextureFormat::BGR8 => VK_FORMAT_B8G8R8_UNORM,
        TextureFormat::B5G6R5 => VK_FORMAT_R5G6B5_UNORM_PACK16,
        TextureFormat::R5G6B5 => VK_FORMAT_B5G6R5_UNORM_PACK16,
        TextureFormat::RGB16 => VK_FORMAT_R16G16B16_UNORM,
        TextureFormat::RGB16F => VK_FORMAT_R16G16B16_SFLOAT,
        TextureFormat::RGB32F => VK_FORMAT_R32G32B32_SFLOAT,
        TextureFormat::RGB8sRGB => VK_FORMAT_R8G8B8_SRGB,
        TextureFormat::RGBA8 => VK_FORMAT_R8G8B8A8_UNORM,
        TextureFormat::RGBA16 => VK_FORMAT_R16G16B16A16_UNORM,
        TextureFormat::RGBA16F => VK_FORMAT_R16G16B16A16_SFLOAT,
        TextureFormat::RGBA32F => VK_FORMAT_R32G32B32A32_SFLOAT,
        TextureFormat::RGB10A2 => VK_FORMAT_A2B10G10R10_UNORM_PACK32,
        TextureFormat::RGBA10x6 => VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16,
        TextureFormat::RGBA8sRGB => VK_FORMAT_R8G8B8A8_SRGB,
        TextureFormat::BGRA8 => VK_FORMAT_B8G8R8A8_UNORM,
        TextureFormat::BGR10A2 => VK_FORMAT_A2R10G10B10_UNORM_PACK32,
        TextureFormat::BGRA8sRGB => VK_FORMAT_B8G8R8A8_SRGB,
        TextureFormat::ABGR4 => VK_FORMAT_R4G4B4A4_UNORM_PACK16,
        TextureFormat::ARGB4 => VK_FORMAT_B4G4R4A4_UNORM_PACK16,
        TextureFormat::RGB8ETC2 => VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK,
        TextureFormat::RGB8ETC2sRGB => VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK,
        TextureFormat::RGB8BC1 => VK_FORMAT_BC1_RGB_UNORM_BLOCK,
        TextureFormat::RGBA8BC1 => VK_FORMAT_BC1_RGBA_UNORM_BLOCK,
        TextureFormat::RGBA8BC1sRGB => VK_FORMAT_BC1_RGBA_SRGB_BLOCK,
        TextureFormat::YUV8P2_420 => VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
        TextureFormat::YUV8P3_420 => VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM,
        TextureFormat::YUV10x6P2_420 => VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16,
        TextureFormat::YUV8P2_422 => VK_FORMAT_G8_B8R8_2PLANE_422_UNORM,
        TextureFormat::YUV8P3_422 => VK_FORMAT_G8_B8_R8_3PLANE_422_UNORM,
        TextureFormat::YUV10x6P2_422 => VK_FORMAT_G10X6_B10X6R10X6_2PLANE_422_UNORM_3PACK16,
        TextureFormat::YUV8P2_444 => VK_FORMAT_G8_B8R8_2PLANE_444_UNORM,
        TextureFormat::YUV8P3_444 => VK_FORMAT_G8_B8_R8_3PLANE_444_UNORM,
        TextureFormat::YUV10x6P2_444 => VK_FORMAT_G10X6_B10X6R10X6_2PLANE_444_UNORM_3PACK16,
        TextureFormat::S8 => VK_FORMAT_S8_UINT,
        TextureFormat::D16 => VK_FORMAT_D16_UNORM,
        TextureFormat::D32F => VK_FORMAT_D32_SFLOAT,
        TextureFormat::D24S8 => VK_FORMAT_D24_UNORM_S8_UINT,
        TextureFormat::D32FS8 => VK_FORMAT_D32_SFLOAT_S8_UINT,
        TextureFormat::Unsupported
        | TextureFormat::A8
        | TextureFormat::BGR10XR
        | TextureFormat::BGRA10x6XR
        | TextureFormat::External => VK_FORMAT_UNDEFINED,
    }
}

/// Exact port of `GetVkImageAspectFlags`.
#[inline]
pub const fn get_vk_image_aspect_flags(format: TextureFormat) -> u32 {
    match format {
        TextureFormat::S8 => VK_IMAGE_ASPECT_STENCIL_BIT,
        TextureFormat::D16 | TextureFormat::D32F => VK_IMAGE_ASPECT_DEPTH_BIT,
        TextureFormat::D24S8 | TextureFormat::D32FS8 => {
            VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT
        }
        _ => VK_IMAGE_ASPECT_COLOR_BIT,
    }
}

/// Exact port of `DsTypeEnumToVkDs`.
#[inline]
pub const fn ds_type_enum_to_vk_ds(ds_type: DescriptorType) -> u32 {
    match ds_type {
        DescriptorType::UniformBuffer => VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
        DescriptorType::UniformBufferDynamic => VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC,
        DescriptorType::TextureSampler => VK_DESCRIPTOR_TYPE_SAMPLER,
        DescriptorType::Texture => VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE,
        DescriptorType::CombinedTextureSampler => VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
        DescriptorType::StorageBuffer => VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
        DescriptorType::StorageBufferDynamic => VK_DESCRIPTOR_TYPE_STORAGE_BUFFER_DYNAMIC,
        DescriptorType::InputAttachment => VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT,
        DescriptorType::StorageTexture => VK_DESCRIPTOR_TYPE_STORAGE_IMAGE,
    }
}

/// Exact port of `PipelineStageFlagsToVkShaderStageFlags`.
#[inline]
pub const fn pipeline_stage_flags_to_vk_shader_stage_flags(stage_flags: u8) -> u32 {
    let mut vk_flags = 0u32;
    if (stage_flags & pipeline_stage_flags::VERTEX_SHADER) != 0 {
        vk_flags |= VK_SHADER_STAGE_VERTEX_BIT;
    }
    if (stage_flags & pipeline_stage_flags::FRAGMENT_SHADER) != 0 {
        vk_flags |= VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    if (stage_flags & pipeline_stage_flags::COMPUTE) != 0 {
        vk_flags |= VK_SHADER_STAGE_COMPUTE_BIT;
    }
    vk_flags
}

/// Exact port of `PipelineStageFlagsToVkPipelineStageFlags`.
#[inline]
pub const fn pipeline_stage_flags_to_vk_pipeline_stage_flags(stage_flags: u8) -> u32 {
    let mut vk_flags = 0u32;
    if (stage_flags & pipeline_stage_flags::VERTEX_SHADER) != 0 {
        vk_flags |= VK_PIPELINE_STAGE_VERTEX_SHADER_BIT;
    }
    if (stage_flags & pipeline_stage_flags::FRAGMENT_SHADER) != 0 {
        vk_flags |= VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
    }
    if (stage_flags & pipeline_stage_flags::COMPUTE) != 0 {
        vk_flags |= VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
    }
    vk_flags
}

/// Exact port of `VkImageLayoutToPipelineSrcStageFlags`.
#[inline]
pub const fn vk_image_layout_to_pipeline_src_stage_flags(
    layout: u32,
    shader_read_only_src_stage_mask: u32,
) -> u32 {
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
        VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL => shader_read_only_src_stage_mask,
        VK_IMAGE_LAYOUT_PREINITIALIZED => VK_PIPELINE_STAGE_HOST_BIT,
        VK_IMAGE_LAYOUT_PRESENT_SRC_KHR => VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
        _ => VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
    }
}

/// Exact port of `VkImageLayoutToSrcAccessMask`.
#[inline]
pub const fn vk_image_layout_to_src_access_mask(layout: u32, usage_flags: u32) -> u32 {
    match layout {
        VK_IMAGE_LAYOUT_GENERAL => {
            let mut flags = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_TRANSFER_WRITE_BIT;
            if (usage_flags & VK_IMAGE_USAGE_STORAGE_BIT) != 0 {
                flags |= VK_ACCESS_SHADER_WRITE_BIT;
            }
            flags
        }
        VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL => VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
        VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL => {
            VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
        }
        VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL => VK_ACCESS_TRANSFER_WRITE_BIT,
        VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL
        | VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL
        | VK_IMAGE_LAYOUT_PRESENT_SRC_KHR
        | VK_IMAGE_LAYOUT_PREINITIALIZED => 0,
        _ => 0,
    }
}

/// Planned Vulkan image memory barrier produced by [`plan_image_memory_barrier`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ImageMemoryBarrierPlan {
    pub needed: bool,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
    pub old_layout: u32,
    pub new_layout: u32,
    pub src_queue_family_index: u32,
    pub dst_queue_family_index: u32,
    pub aspect_mask: u32,
    pub base_mip_level: u32,
    pub level_count: u32,
    pub base_array_layer: u32,
    pub layer_count: u32,
}

/// Exact port of `CreateVulkanImageMemoryBarrier` logic.
#[inline]
#[allow(clippy::too_many_arguments)]
pub const fn plan_image_memory_barrier(
    shared_context_queue_index: u32,
    sharing_mode: u32,
    image_usage_flags: u32,
    aspect_mask: u32,
    current_layout: u32,
    mut current_queue_index: u32,
    new_layout: u32,
    dst_access_mask: u32,
    mut new_queue_family_index: u32,
) -> ImageMemoryBarrierPlan {
    if sharing_mode == VK_SHARING_MODE_EXCLUSIVE {
        if new_queue_family_index == VK_QUEUE_FAMILY_IGNORED {
            new_queue_family_index = shared_context_queue_index;
        }
        if current_queue_index == VK_QUEUE_FAMILY_IGNORED {
            current_queue_index = shared_context_queue_index;
        }
    }

    // If old and new layout are the same and the layout is a read-only layout,
    // there is no need to put in a barrier unless we also need to switch queues.
    if new_layout == current_layout
        && current_queue_index == new_queue_family_index
        && (current_layout == VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL
            || current_layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL
            || current_layout == VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL)
    {
        return ImageMemoryBarrierPlan {
            needed: false,
            src_access_mask: 0,
            dst_access_mask: 0,
            old_layout: current_layout,
            new_layout,
            src_queue_family_index: current_queue_index,
            dst_queue_family_index: new_queue_family_index,
            aspect_mask,
            base_mip_level: 0,
            level_count: VK_REMAINING_MIP_LEVELS,
            base_array_layer: 0,
            layer_count: 1,
        };
    }

    let src_access_mask = vk_image_layout_to_src_access_mask(current_layout, image_usage_flags);

    ImageMemoryBarrierPlan {
        needed: true,
        src_access_mask,
        dst_access_mask,
        old_layout: current_layout,
        new_layout,
        src_queue_family_index: current_queue_index,
        dst_queue_family_index: new_queue_family_index,
        aspect_mask,
        base_mip_level: 0,
        level_count: VK_REMAINING_MIP_LEVELS,
        base_array_layer: 0,
        layer_count: 1,
    }
}

/// Exact port of `RenderPassDescWillLoadMSAAFromResolve`.
#[inline]
pub const fn render_pass_desc_will_load_msaa_from_resolve(desc: &RenderPassCoreDesc) -> bool {
    desc.resolve.format != TextureFormat::Unsupported as u8
        && desc.resolve.load_op == LoadOp::Load as u8
}

/// Exact port of `RenderPassDescWillImplicitlyLoadMSAA`.
#[inline]
pub const fn render_pass_desc_will_implicitly_load_msaa(desc: &RenderPassCoreDesc) -> bool {
    desc.color.sample_count == SampleCount::K1 as u8 && desc.sample_count > SampleCount::K1 as u8
}

/// Exact port of `MakePipelineCompatibleRenderPass`.
#[inline]
pub const fn make_pipeline_compatible_render_pass(desc: &RenderPassCoreDesc) -> RenderPassCoreDesc {
    let mut compatible = *desc;
    let has_resolve = desc.resolve.format != TextureFormat::Unsupported as u8;
    let need_load_msaa_from_resolve = render_pass_desc_will_load_msaa_from_resolve(desc);

    compatible.color.load_op = if need_load_msaa_from_resolve {
        LoadOp::Discard as u8
    } else {
        LoadOp::Clear as u8
    };
    compatible.color.store_op = if has_resolve {
        StoreOp::Discard as u8
    } else {
        StoreOp::Store as u8
    };
    compatible.resolve.load_op = if need_load_msaa_from_resolve {
        LoadOp::Load as u8
    } else {
        LoadOp::Discard as u8
    };
    compatible.resolve.store_op = if has_resolve {
        StoreOp::Store as u8
    } else {
        StoreOp::Discard as u8
    };
    compatible.depth_stencil.load_op = LoadOp::Clear as u8;
    compatible.depth_stencil.store_op = StoreOp::Discard as u8;
    compatible
}

/// Planned Vulkan descriptor set layout binding (without raw sampler pointer).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct DescriptorLayoutBindingPlan {
    pub binding: u32,
    pub descriptor_type: u32,
    pub descriptor_count: u32,
    pub stage_flags: u32,
    pub source_index: u32,
}

/// Input descriptor entry mirroring `skgpu::graphite::DescriptorData` scalar fields.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct DescriptorDataInput {
    pub descriptor_type: u8,
    pub pipeline_stage_flags: u8,
    pub count: u32,
    pub binding_index: i32,
}

/// Plans `VkDescriptorSetLayoutBinding` entries from `DescriptorData` inputs, skipping zero-count
/// descriptors exactly as `DescriptorDataToVkDescSetLayout` does.
pub fn plan_descriptor_set_layout_bindings(
    descriptors: &[DescriptorDataInput],
) -> Vec<DescriptorLayoutBindingPlan> {
    let mut out = Vec::with_capacity(descriptors.len());
    for (idx, d) in descriptors.iter().enumerate() {
        if d.count != 0 {
            let ds_type = DescriptorType::from_u8(d.descriptor_type)
                .unwrap_or(DescriptorType::UniformBuffer);
            out.push(DescriptorLayoutBindingPlan {
                binding: d.binding_index as u32,
                descriptor_type: ds_type_enum_to_vk_ds(ds_type),
                descriptor_count: d.count,
                stage_flags: pipeline_stage_flags_to_vk_shader_stage_flags(d.pipeline_stage_flags),
                source_index: idx as u32,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_roundtrips() {
        let all_mapped = [
            (TextureFormat::R8, VK_FORMAT_R8_UNORM),
            (TextureFormat::R16, VK_FORMAT_R16_UNORM),
            (TextureFormat::R16F, VK_FORMAT_R16_SFLOAT),
            (TextureFormat::R32F, VK_FORMAT_R32_SFLOAT),
            (TextureFormat::RG8, VK_FORMAT_R8G8_UNORM),
            (TextureFormat::RG16, VK_FORMAT_R16G16_UNORM),
            (TextureFormat::RG16F, VK_FORMAT_R16G16_SFLOAT),
            (TextureFormat::RG32F, VK_FORMAT_R32G32_SFLOAT),
            (TextureFormat::RGB8, VK_FORMAT_R8G8B8_UNORM),
            (TextureFormat::BGR8, VK_FORMAT_B8G8R8_UNORM),
            (TextureFormat::B5G6R5, VK_FORMAT_R5G6B5_UNORM_PACK16),
            (TextureFormat::R5G6B5, VK_FORMAT_B5G6R5_UNORM_PACK16),
            (TextureFormat::RGB16, VK_FORMAT_R16G16B16_UNORM),
            (TextureFormat::RGB16F, VK_FORMAT_R16G16B16_SFLOAT),
            (TextureFormat::RGB32F, VK_FORMAT_R32G32B32_SFLOAT),
            (TextureFormat::RGB8sRGB, VK_FORMAT_R8G8B8_SRGB),
            (TextureFormat::RGBA8, VK_FORMAT_R8G8B8A8_UNORM),
            (TextureFormat::RGBA16, VK_FORMAT_R16G16B16A16_UNORM),
            (TextureFormat::RGBA16F, VK_FORMAT_R16G16B16A16_SFLOAT),
            (TextureFormat::RGBA32F, VK_FORMAT_R32G32B32A32_SFLOAT),
            (TextureFormat::RGB10A2, VK_FORMAT_A2B10G10R10_UNORM_PACK32),
            (
                TextureFormat::RGBA10x6,
                VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16,
            ),
            (TextureFormat::RGBA8sRGB, VK_FORMAT_R8G8B8A8_SRGB),
            (TextureFormat::BGRA8, VK_FORMAT_B8G8R8A8_UNORM),
            (TextureFormat::BGR10A2, VK_FORMAT_A2R10G10B10_UNORM_PACK32),
            (TextureFormat::BGRA8sRGB, VK_FORMAT_B8G8R8A8_SRGB),
            (TextureFormat::ABGR4, VK_FORMAT_R4G4B4A4_UNORM_PACK16),
            (TextureFormat::ARGB4, VK_FORMAT_B4G4R4A4_UNORM_PACK16),
            (TextureFormat::RGB8ETC2, VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK),
            (
                TextureFormat::RGB8ETC2sRGB,
                VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK,
            ),
            (TextureFormat::RGB8BC1, VK_FORMAT_BC1_RGB_UNORM_BLOCK),
            (TextureFormat::RGBA8BC1, VK_FORMAT_BC1_RGBA_UNORM_BLOCK),
            (
                TextureFormat::RGBA8BC1sRGB,
                VK_FORMAT_BC1_RGBA_SRGB_BLOCK,
            ),
            (TextureFormat::YUV8P2_420, VK_FORMAT_G8_B8R8_2PLANE_420_UNORM),
            (
                TextureFormat::YUV8P3_420,
                VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM,
            ),
            (
                TextureFormat::YUV10x6P2_420,
                VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16,
            ),
            (TextureFormat::YUV8P2_422, VK_FORMAT_G8_B8R8_2PLANE_422_UNORM),
            (
                TextureFormat::YUV8P3_422,
                VK_FORMAT_G8_B8_R8_3PLANE_422_UNORM,
            ),
            (
                TextureFormat::YUV10x6P2_422,
                VK_FORMAT_G10X6_B10X6R10X6_2PLANE_422_UNORM_3PACK16,
            ),
            (TextureFormat::YUV8P2_444, VK_FORMAT_G8_B8R8_2PLANE_444_UNORM),
            (
                TextureFormat::YUV8P3_444,
                VK_FORMAT_G8_B8_R8_3PLANE_444_UNORM,
            ),
            (
                TextureFormat::YUV10x6P2_444,
                VK_FORMAT_G10X6_B10X6R10X6_2PLANE_444_UNORM_3PACK16,
            ),
            (TextureFormat::S8, VK_FORMAT_S8_UINT),
            (TextureFormat::D16, VK_FORMAT_D16_UNORM),
            (TextureFormat::D32F, VK_FORMAT_D32_SFLOAT),
            (TextureFormat::D24S8, VK_FORMAT_D24_UNORM_S8_UINT),
            (TextureFormat::D32FS8, VK_FORMAT_D32_SFLOAT_S8_UINT),
        ];

        for (tf, vk) in all_mapped {
            assert_eq!(texture_format_to_vk_format(tf), vk);
            assert_eq!(vk_format_to_texture_format(vk), tf);
        }

        assert_eq!(
            texture_format_to_vk_format(TextureFormat::External),
            VK_FORMAT_UNDEFINED
        );
        assert_eq!(
            texture_format_to_vk_format(TextureFormat::A8),
            VK_FORMAT_UNDEFINED
        );
        assert_eq!(
            vk_format_to_texture_format(VK_FORMAT_UNDEFINED),
            TextureFormat::Unsupported
        );
    }

    #[test]
    fn test_aspect_flags() {
        assert_eq!(
            get_vk_image_aspect_flags(TextureFormat::S8),
            VK_IMAGE_ASPECT_STENCIL_BIT
        );
        assert_eq!(
            get_vk_image_aspect_flags(TextureFormat::D16),
            VK_IMAGE_ASPECT_DEPTH_BIT
        );
        assert_eq!(
            get_vk_image_aspect_flags(TextureFormat::D32F),
            VK_IMAGE_ASPECT_DEPTH_BIT
        );
        assert_eq!(
            get_vk_image_aspect_flags(TextureFormat::D24S8),
            VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT
        );
        assert_eq!(
            get_vk_image_aspect_flags(TextureFormat::D32FS8),
            VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT
        );
        assert_eq!(
            get_vk_image_aspect_flags(TextureFormat::RGBA8),
            VK_IMAGE_ASPECT_COLOR_BIT
        );
    }

    #[test]
    fn test_image_memory_barrier_skip_readonly_same_queue() {
        let plan = plan_image_memory_barrier(
            0,
            VK_SHARING_MODE_EXCLUSIVE,
            VK_IMAGE_USAGE_SAMPLED_BIT,
            VK_IMAGE_ASPECT_COLOR_BIT,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            VK_QUEUE_FAMILY_IGNORED,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            VK_ACCESS_SHADER_READ_BIT,
            VK_QUEUE_FAMILY_IGNORED,
        );
        assert!(!plan.needed);

        // Changing queue family forces barrier even for read-only layout.
        let plan_queue = plan_image_memory_barrier(
            0,
            VK_SHARING_MODE_EXCLUSIVE,
            VK_IMAGE_USAGE_SAMPLED_BIT,
            VK_IMAGE_ASPECT_COLOR_BIT,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            0,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            VK_ACCESS_SHADER_READ_BIT,
            VK_QUEUE_FAMILY_EXTERNAL,
        );
        assert!(plan_queue.needed);
        assert_eq!(plan_queue.src_queue_family_index, 0);
        assert_eq!(plan_queue.dst_queue_family_index, VK_QUEUE_FAMILY_EXTERNAL);
        assert_eq!(plan_queue.src_access_mask, 0);
    }

    #[test]
    fn test_general_layout_access_mask_storage() {
        let base = vk_image_layout_to_src_access_mask(VK_IMAGE_LAYOUT_GENERAL, 0);
        assert_eq!(
            base,
            VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_TRANSFER_WRITE_BIT
        );
        let with_storage =
            vk_image_layout_to_src_access_mask(VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_USAGE_STORAGE_BIT);
        assert_eq!(with_storage, base | VK_ACCESS_SHADER_WRITE_BIT);
    }

    #[test]
    fn test_make_pipeline_compatible_render_pass() {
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
                TextureFormat::D24S8,
                LoadOp::Load,
                StoreOp::Store,
                SampleCount::K4,
            ),
            sample_count: SampleCount::K4 as u8,
            write_swizzle_key: 0,
            dst_read_strategy: 3,
        };
        assert!(render_pass_desc_will_load_msaa_from_resolve(&rp));
        assert!(!render_pass_desc_will_implicitly_load_msaa(&rp));
        let compat = make_pipeline_compatible_render_pass(&rp);
        assert_eq!(compat.color.load_op, LoadOp::Discard as u8);
        assert_eq!(compat.color.store_op, StoreOp::Discard as u8);
        assert_eq!(compat.resolve.load_op, LoadOp::Load as u8);
        assert_eq!(compat.resolve.store_op, StoreOp::Store as u8);
        assert_eq!(compat.depth_stencil.load_op, LoadOp::Clear as u8);
        assert_eq!(compat.depth_stencil.store_op, StoreOp::Discard as u8);
    }
}
