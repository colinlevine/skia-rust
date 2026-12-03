//! Pure safe Rust port of `src/gpu/graphite/vk/VulkanComputePipeline.cpp`.

use crate::descriptor_pool::{DescriptorType, PIPELINE_STAGE_COMPUTE};
use crate::vk_constants::*;

/// Matches `skgpu::graphite::ComputeStep::ResourceType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ComputeResourceType {
    UniformBuffer = 0,
    StorageBuffer = 1,
    ReadOnlyStorageBuffer = 2,
    IndirectBuffer = 3,
    WriteOnlyStorageTexture = 4,
    ReadOnlyTexture = 5,
    SampledTexture = 6,
}

impl ComputeResourceType {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::UniformBuffer),
            1 => Some(Self::StorageBuffer),
            2 => Some(Self::ReadOnlyStorageBuffer),
            3 => Some(Self::IndirectBuffer),
            4 => Some(Self::WriteOnlyStorageTexture),
            5 => Some(Self::ReadOnlyTexture),
            6 => Some(Self::SampledTexture),
            _ => None,
        }
    }
}

/// Planned binding entry for a compute pipeline resource.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ComputeBindingPlan {
    pub descriptor_type: DescriptorType,
    pub count: u32,
    pub binding_index: i32,
    pub stage_flags: u8,
    pub buffer_access_flags: u32,
}

/// Maps a single `ComputeStep::ResourceType` to its `(DescriptorType, VkAccessFlags)`.
#[inline]
pub const fn map_compute_resource_type(res_type: ComputeResourceType) -> (DescriptorType, u32) {
    match res_type {
        ComputeResourceType::UniformBuffer => {
            (DescriptorType::UniformBuffer, VK_ACCESS_UNIFORM_READ_BIT)
        }
        ComputeResourceType::StorageBuffer | ComputeResourceType::IndirectBuffer => (
            DescriptorType::StorageBuffer,
            VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT,
        ),
        ComputeResourceType::ReadOnlyStorageBuffer => {
            (DescriptorType::StorageBuffer, VK_ACCESS_SHADER_READ_BIT)
        }
        ComputeResourceType::WriteOnlyStorageTexture => (DescriptorType::StorageTexture, 0),
        ComputeResourceType::ReadOnlyTexture => (DescriptorType::Texture, 0),
        ComputeResourceType::SampledTexture => (DescriptorType::CombinedTextureSampler, 0),
    }
}

/// Plans all descriptor bindings and buffer access flags for a `VulkanComputePipeline`.
pub fn plan_compute_bindings(resource_types: &[ComputeResourceType]) -> Vec<ComputeBindingPlan> {
    let mut plans = Vec::with_capacity(resource_types.len());
    for (idx, &res_type) in resource_types.iter().enumerate() {
        let (descriptor_type, buffer_access_flags) = map_compute_resource_type(res_type);
        plans.push(ComputeBindingPlan {
            descriptor_type,
            count: 1,
            binding_index: idx as i32,
            stage_flags: PIPELINE_STAGE_COMPUTE,
            buffer_access_flags,
        });
    }
    plans
}

/// Computes `VkPipelineShaderStageCreateInfo::flags` for a compute pipeline stage.
///
/// When `use_subgroups` is true, sets
/// `VK_PIPELINE_SHADER_STAGE_CREATE_ALLOW_VARYING_SUBGROUP_SIZE_BIT` so `sk_SubgroupSize` reflects
/// the actual compiled SIMD width on SPIR-V < 1.6.
#[inline]
pub const fn compute_stage_create_flags(use_subgroups: bool) -> u32 {
    if use_subgroups {
        VK_PIPELINE_SHADER_STAGE_CREATE_ALLOW_VARYING_SUBGROUP_SIZE_BIT
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plan_compute_bindings() {
        let resources = [
            ComputeResourceType::UniformBuffer,
            ComputeResourceType::StorageBuffer,
            ComputeResourceType::ReadOnlyStorageBuffer,
            ComputeResourceType::IndirectBuffer,
            ComputeResourceType::WriteOnlyStorageTexture,
            ComputeResourceType::ReadOnlyTexture,
            ComputeResourceType::SampledTexture,
        ];
        let plans = plan_compute_bindings(&resources);
        assert_eq!(plans.len(), 7);
        assert_eq!(plans[0].descriptor_type, DescriptorType::UniformBuffer);
        assert_eq!(plans[0].buffer_access_flags, VK_ACCESS_UNIFORM_READ_BIT);
        assert_eq!(plans[1].descriptor_type, DescriptorType::StorageBuffer);
        assert_eq!(
            plans[1].buffer_access_flags,
            VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT
        );
        assert_eq!(plans[2].buffer_access_flags, VK_ACCESS_SHADER_READ_BIT);
        assert_eq!(plans[3].descriptor_type, DescriptorType::StorageBuffer);
        assert_eq!(plans[4].descriptor_type, DescriptorType::StorageTexture);
        assert_eq!(plans[4].buffer_access_flags, 0);
        assert_eq!(plans[5].descriptor_type, DescriptorType::Texture);
        assert_eq!(
            plans[6].descriptor_type,
            DescriptorType::CombinedTextureSampler
        );
        for (i, p) in plans.iter().enumerate() {
            assert_eq!(p.binding_index, i as i32);
            assert_eq!(p.count, 1);
            assert_eq!(p.stage_flags, PIPELINE_STAGE_COMPUTE);
        }
    }

    #[test]
    fn test_compute_stage_flags() {
        assert_eq!(compute_stage_create_flags(false), 0);
        assert_eq!(
            compute_stage_create_flags(true),
            VK_PIPELINE_SHADER_STAGE_CREATE_ALLOW_VARYING_SUBGROUP_SIZE_BIT
        );
    }
}
