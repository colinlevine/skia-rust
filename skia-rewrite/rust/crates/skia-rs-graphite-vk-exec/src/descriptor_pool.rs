//! Pure safe Rust port of `src/gpu/graphite/vk/VulkanDescriptorPool.cpp`
//! and `src/gpu/graphite/vk/VulkanDescriptorSet.cpp`.

use crate::vk_constants::*;

/// Conservative overestimation of a maximum number of descriptors of any given type that can be
/// requested per descriptor set (`VulkanDescriptorPool::kMaxNumDescriptors`).
pub const MAX_NUM_DESCRIPTORS: u32 = 1024;

/// Matches `skgpu::graphite::DescriptorType` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DescriptorType {
    UniformBuffer = 0,
    UniformBufferDynamic = 1,
    TextureSampler = 2,
    Texture = 3,
    CombinedTextureSampler = 4,
    StorageBuffer = 5,
    StorageBufferDynamic = 6,
    InputAttachment = 7,
    StorageTexture = 8,
}

pub const DESCRIPTOR_TYPE_COUNT: usize = 9;

impl DescriptorType {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::UniformBuffer),
            1 => Some(Self::UniformBufferDynamic),
            2 => Some(Self::TextureSampler),
            3 => Some(Self::Texture),
            4 => Some(Self::CombinedTextureSampler),
            5 => Some(Self::StorageBuffer),
            6 => Some(Self::StorageBufferDynamic),
            7 => Some(Self::InputAttachment),
            8 => Some(Self::StorageTexture),
            _ => None,
        }
    }
}

/// Bitflags matching `skgpu::graphite::PipelineStageFlags` (`uint8_t`).
pub const PIPELINE_STAGE_VERTEX_SHADER: u8 = 0b001;
pub const PIPELINE_STAGE_FRAGMENT_SHADER: u8 = 0b010;
pub const PIPELINE_STAGE_COMPUTE: u8 = 0b100;

/// Pure Rust representation of `skgpu::graphite::DescriptorData` (excluding pointer fields).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DescriptorDataDesc {
    pub desc_type: DescriptorType,
    pub count: u32,
    pub binding_index: i32,
    pub stage_flags: u8,
}

/// Pure Rust equivalent of `VkDescriptorPoolSize`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DescriptorPoolSizeDesc {
    pub vk_type: u32,
    pub descriptor_count: u32,
}

/// Maps Graphite `DescriptorType` to `VkDescriptorType` (`DsTypeEnumToVkDs`).
#[inline]
pub const fn ds_type_to_vk(desc_type: DescriptorType) -> u32 {
    match desc_type {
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

/// Exact port of `VulkanDescriptorPool::Make` pool size consolidation and validation.
///
/// Consolidates identical `VkDescriptorType` entries, validates that no single descriptor type
/// exceeds `MAX_NUM_DESCRIPTORS` per set, and scales each count by `num_sets`.
/// Returns `None` if `requested_desc_counts` is empty, `num_sets == 0`, any binding has count 0,
/// or cumulative count for any type exceeds `MAX_NUM_DESCRIPTORS`.
pub fn consolidate_pool_sizes(
    requested_desc_counts: &[DescriptorDataDesc],
    num_sets: u32,
) -> Option<Vec<DescriptorPoolSizeDesc>> {
    if requested_desc_counts.is_empty() || num_sets == 0 {
        return None;
    }

    let mut pool_sizes: Vec<DescriptorPoolSizeDesc> =
        Vec::with_capacity(requested_desc_counts.len().min(DESCRIPTOR_TYPE_COUNT));

    for desc in requested_desc_counts {
        if desc.count == 0 {
            return None;
        }
        let vk_type = ds_type_to_vk(desc.desc_type);
        if let Some(existing) = pool_sizes.iter_mut().find(|e| e.vk_type == vk_type) {
            existing.descriptor_count = existing.descriptor_count.saturating_add(desc.count);
        } else {
            pool_sizes.push(DescriptorPoolSizeDesc {
                vk_type,
                descriptor_count: desc.count,
            });
        }
    }

    for entry in &mut pool_sizes {
        if entry.descriptor_count > MAX_NUM_DESCRIPTORS {
            return None;
        }
        entry.descriptor_count = entry.descriptor_count.checked_mul(num_sets)?;
    }

    Some(pool_sizes)
}

/// Exact port of `VulkanDescriptorSet::Make` error handling for Imagination driver pool leak
/// workaround (`mustLeakDescriptorPoolOnError`).
#[inline]
pub const fn should_leak_descriptor_pool_on_error(
    must_leak_on_error: bool,
    vk_result: i32,
) -> bool {
    must_leak_on_error
        && (vk_result == VK_ERROR_OUT_OF_HOST_MEMORY || vk_result == VK_ERROR_OUT_OF_DEVICE_MEMORY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_consolidate_empty_or_zero_sets() {
        assert!(consolidate_pool_sizes(&[], 16).is_none());
        let d = [DescriptorDataDesc {
            desc_type: DescriptorType::UniformBufferDynamic,
            count: 1,
            binding_index: 0,
            stage_flags: PIPELINE_STAGE_VERTEX_SHADER,
        }];
        assert!(consolidate_pool_sizes(&d, 0).is_none());
    }

    #[test]
    fn test_consolidate_merges_duplicate_types() {
        let descs = [
            DescriptorDataDesc {
                desc_type: DescriptorType::StorageBuffer,
                count: 2,
                binding_index: 0,
                stage_flags: PIPELINE_STAGE_COMPUTE,
            },
            DescriptorDataDesc {
                desc_type: DescriptorType::UniformBuffer,
                count: 1,
                binding_index: 1,
                stage_flags: PIPELINE_STAGE_COMPUTE,
            },
            DescriptorDataDesc {
                desc_type: DescriptorType::StorageBuffer,
                count: 3,
                binding_index: 2,
                stage_flags: PIPELINE_STAGE_COMPUTE,
            },
        ];
        let sizes = consolidate_pool_sizes(&descs, 16).unwrap();
        assert_eq!(sizes.len(), 2);
        assert_eq!(
            sizes[0],
            DescriptorPoolSizeDesc {
                vk_type: VK_DESCRIPTOR_TYPE_STORAGE_BUFFER,
                descriptor_count: 80,
            }
        );
        assert_eq!(
            sizes[1],
            DescriptorPoolSizeDesc {
                vk_type: VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
                descriptor_count: 16,
            }
        );
    }

    #[test]
    fn test_consolidate_rejects_over_limit() {
        let descs = [
            DescriptorDataDesc {
                desc_type: DescriptorType::StorageBuffer,
                count: 600,
                binding_index: 0,
                stage_flags: PIPELINE_STAGE_COMPUTE,
            },
            DescriptorDataDesc {
                desc_type: DescriptorType::StorageBuffer,
                count: 500,
                binding_index: 1,
                stage_flags: PIPELINE_STAGE_COMPUTE,
            },
        ];
        assert!(consolidate_pool_sizes(&descs, 4).is_none());
    }

    #[test]
    fn test_should_leak_pool_on_oom() {
        assert!(should_leak_descriptor_pool_on_error(
            true,
            VK_ERROR_OUT_OF_HOST_MEMORY
        ));
        assert!(should_leak_descriptor_pool_on_error(
            true,
            VK_ERROR_OUT_OF_DEVICE_MEMORY
        ));
        assert!(!should_leak_descriptor_pool_on_error(
            true,
            VK_ERROR_DEVICE_LOST
        ));
        assert!(!should_leak_descriptor_pool_on_error(
            false,
            VK_ERROR_OUT_OF_DEVICE_MEMORY
        ));
    }
}
