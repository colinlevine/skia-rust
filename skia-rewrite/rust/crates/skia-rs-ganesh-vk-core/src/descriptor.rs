//! Safe Rust implementation of `GrVkSemaphore.cpp`, `GrVkDescriptorPool.cpp`,
//! `GrVkDescriptorSet.cpp`, and `GrVkDescriptorSetManager.cpp` algorithmic logic.
//!
//! Covers semaphore wrap ownership/signal/wait flags, descriptor pool compatibility
//! & exponential growth curve, visibility -> `VkShaderStageFlags`, descriptor layout
//! binding count & descriptor-per-set accounting, allocation error pool-leak rules,
//! and descriptor set manager compatibility.

use crate::vk_constants::{
    GR_SHADER_FLAG_FRAGMENT, GR_SHADER_FLAG_VERTEX, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
    VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
    VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER, VK_ERROR_OUT_OF_DEVICE_MEMORY,
    VK_ERROR_OUT_OF_HOST_MEMORY, VK_SHADER_STAGE_FRAGMENT_BIT, VK_SHADER_STAGE_VERTEX_BIT,
};

// ============================================================================
// GrVkSemaphore wrap flags
// ============================================================================

/// Mirrors `GrSemaphoreWrapType` (`kWillSignal = 0`, `kWillWait = 1`).
pub const SEMAPHORE_WRAP_WILL_SIGNAL: u32 = 0;
pub const SEMAPHORE_WRAP_WILL_WAIT: u32 = 1;

/// Mirrors `GrWrapOwnership` (`kBorrow = 0`, `kAdopt = 1`).
pub const WRAP_OWNERSHIP_BORROW: u32 = 0;
pub const WRAP_OWNERSHIP_ADOPT: u32 = 1;

/// Resolved flags for `GrVkSemaphore::MakeWrapped`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct SemaphoreWrapPlan {
    pub prohibit_signal: bool,
    pub prohibit_wait: bool,
    pub is_owned: bool,
}

#[inline]
pub const fn plan_semaphore_wrap(wrap_type: u32, ownership: u32) -> SemaphoreWrapPlan {
    SemaphoreWrapPlan {
        prohibit_signal: wrap_type == SEMAPHORE_WRAP_WILL_WAIT,
        prohibit_wait: wrap_type == SEMAPHORE_WRAP_WILL_SIGNAL,
        is_owned: ownership != WRAP_OWNERSHIP_BORROW,
    }
}

// ============================================================================
// GrVkDescriptorPool & GrVkDescriptorSetManager
// ============================================================================

pub const DESCRIPTOR_POOL_START_NUM: u32 = 16;
pub const DESCRIPTOR_POOL_MAX_DESCRIPTORS: u32 = 1024;

/// Checks `GrVkDescriptorPool::isCompatible`.
#[inline]
pub const fn descriptor_pool_is_compatible(
    pool_type: u32,
    pool_count: u32,
    req_type: u32,
    req_count: u32,
) -> bool {
    pool_type == req_type && req_count <= pool_count
}

/// Maps Ganesh shader visibility bitmask to `VkShaderStageFlags`,
/// matching `visibility_to_vk_stage_flags`.
#[inline]
pub const fn visibility_to_vk_stage_flags(visibility: u32) -> u32 {
    let mut flags = 0u32;
    if (visibility & GR_SHADER_FLAG_VERTEX) != 0 {
        flags |= VK_SHADER_STAGE_VERTEX_BIT;
    }
    if (visibility & GR_SHADER_FLAG_FRAGMENT) != 0 {
        flags |= VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    flags
}

/// Computes `descCountPerSet` for `get_layout_and_desc_count` in `GrVkDescriptorSetManager.cpp`.
pub fn compute_descriptor_count_per_set(
    descriptor_type: u32,
    has_immutable_sampler: &[bool],
    ycbcr_combined_image_sampler_descriptor_count: u32,
) -> u32 {
    match descriptor_type {
        VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER => {
            let mut total = 0u32;
            for &is_immutable in has_immutable_sampler {
                if is_immutable {
                    total += ycbcr_combined_image_sampler_descriptor_count;
                } else {
                    total += 1;
                }
            }
            total
        }
        VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER => 0,
        VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER | VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT => 1,
        _ => 0,
    }
}

/// Computes the next pool size when growing an exhausted `DescriptorPoolManager`,
/// matching `DescriptorPoolManager::getNewPool`.
#[inline]
pub const fn next_descriptor_pool_size(current_max_descriptors: u32, had_existing_pool: bool) -> u32 {
    if !had_existing_pool {
        return current_max_descriptors;
    }
    let new_size = current_max_descriptors.saturating_add((current_max_descriptors + 1) >> 1);
    if new_size < DESCRIPTOR_POOL_MAX_DESCRIPTORS {
        new_size
    } else {
        DESCRIPTOR_POOL_MAX_DESCRIPTORS
    }
}

/// Action returned by `advance_descriptor_pool_count` for `DescriptorPoolManager::getNewDescriptorSet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct DescriptorAllocStep {
    pub can_allocate: bool,
    pub needs_new_pool: bool,
    pub next_max_descriptors: u32,
    pub next_current_count: u32,
}

/// Advances descriptor pool accounting for a single descriptor set allocation.
#[inline]
pub const fn advance_descriptor_pool_count(
    max_descriptors: u32,
    current_descriptor_count: u32,
    desc_count_per_set: u32,
    has_pool: bool,
) -> DescriptorAllocStep {
    if max_descriptors == 0 {
        return DescriptorAllocStep {
            can_allocate: false,
            needs_new_pool: false,
            next_max_descriptors: 0,
            next_current_count: current_descriptor_count,
        };
    }
    let projected = current_descriptor_count.saturating_add(desc_count_per_set);
    if !has_pool || projected > max_descriptors {
        let next_max = next_descriptor_pool_size(max_descriptors, has_pool);
        DescriptorAllocStep {
            can_allocate: true,
            needs_new_pool: true,
            next_max_descriptors: next_max,
            next_current_count: desc_count_per_set,
        }
    } else {
        DescriptorAllocStep {
            can_allocate: true,
            needs_new_pool: false,
            next_max_descriptors: max_descriptors,
            next_current_count: projected,
        }
    }
}

/// Checks whether a failed `vkAllocateDescriptorSets` must leak the descriptor pool
/// (Imagination PowerVR workaround).
#[inline]
pub const fn should_leak_descriptor_pool_on_alloc_error(
    must_leak_on_error: bool,
    vk_result: i32,
) -> bool {
    must_leak_on_error
        && (vk_result == VK_ERROR_OUT_OF_HOST_MEMORY || vk_result == VK_ERROR_OUT_OF_DEVICE_MEMORY)
}

/// Checks `GrVkDescriptorSetManager::isZeroSampler`.
#[inline]
pub const fn descriptor_manager_is_zero_sampler(
    desc_type: u32,
    binding_visibilities_len: usize,
) -> bool {
    desc_type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER && binding_visibilities_len == 0
}

/// Checks `GrVkDescriptorSetManager::isCompatible` against binding visibilities and sampler keys.
pub fn descriptor_manager_is_compatible(
    manager_desc_type: u32,
    req_desc_type: u32,
    manager_visibilities: &[u32],
    manager_sampler_ptrs: &[usize],
    req_visibilities: &[u32],
    req_sampler_ptrs: &[usize],
) -> bool {
    if req_desc_type != manager_desc_type {
        return false;
    }
    if manager_visibilities.len() != req_visibilities.len()
        || manager_sampler_ptrs.len() != req_sampler_ptrs.len()
        || manager_visibilities.len() != manager_sampler_ptrs.len()
    {
        return false;
    }
    for i in 0..manager_visibilities.len() {
        if manager_visibilities[i] != req_visibilities[i]
            || manager_sampler_ptrs[i] != req_sampler_ptrs[i]
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semaphore_wrap_plans() {
        let w = plan_semaphore_wrap(SEMAPHORE_WRAP_WILL_WAIT, WRAP_OWNERSHIP_BORROW);
        assert!(w.prohibit_signal);
        assert!(!w.prohibit_wait);
        assert!(!w.is_owned);

        let s = plan_semaphore_wrap(SEMAPHORE_WRAP_WILL_SIGNAL, WRAP_OWNERSHIP_ADOPT);
        assert!(!s.prohibit_signal);
        assert!(s.prohibit_wait);
        assert!(s.is_owned);
    }

    #[test]
    fn descriptor_pool_growth_and_allocation() {
        assert!(descriptor_pool_is_compatible(
            VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
            32,
            VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
            16
        ));
        assert!(!descriptor_pool_is_compatible(
            VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
            16,
            VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
            32
        ));

        // First allocation with no pool -> keeps start size 16
        let step0 = advance_descriptor_pool_count(DESCRIPTOR_POOL_START_NUM, 0, 2, false);
        assert!(step0.can_allocate);
        assert!(step0.needs_new_pool);
        assert_eq!(step0.next_max_descriptors, 16);
        assert_eq!(step0.next_current_count, 2);

        // Pool overflow -> grows by 1.5x (16 + ((16+1)>>1) = 24)
        let step1 = advance_descriptor_pool_count(16, 16, 2, true);
        assert!(step1.needs_new_pool);
        assert_eq!(step1.next_max_descriptors, 24);
        assert_eq!(step1.next_current_count, 2);

        // Growth clamps at 1024
        assert_eq!(
            next_descriptor_pool_size(900, true),
            DESCRIPTOR_POOL_MAX_DESCRIPTORS
        );

        assert!(should_leak_descriptor_pool_on_alloc_error(
            true,
            VK_ERROR_OUT_OF_DEVICE_MEMORY
        ));
        assert!(!should_leak_descriptor_pool_on_alloc_error(false, VK_ERROR_OUT_OF_HOST_MEMORY));
    }

    #[test]
    fn visibility_and_compatibility_checks() {
        assert_eq!(
            visibility_to_vk_stage_flags(GR_SHADER_FLAG_VERTEX | GR_SHADER_FLAG_FRAGMENT),
            VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT
        );
        assert_eq!(
            compute_descriptor_count_per_set(
                VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
                &[false, true, false],
                3
            ),
            5
        );
        assert!(descriptor_manager_is_zero_sampler(
            VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            0
        ));
        assert!(!descriptor_manager_is_zero_sampler(
            VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER,
            0
        ));
        assert!(descriptor_manager_is_compatible(
            VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            &[2, 2],
            &[0, 0x100],
            &[2, 2],
            &[0, 0x100],
        ));
        assert!(!descriptor_manager_is_compatible(
            VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            &[2, 2],
            &[0, 0x100],
            &[2, 2],
            &[0, 0x200],
        ));
    }
}
