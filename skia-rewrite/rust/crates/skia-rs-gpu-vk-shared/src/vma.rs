//! Safe Rust implementation of policy logic in
//! `src/gpu/vk/vulkanmemoryallocator/VulkanAMDMemoryAllocator.cpp`.
//!
//! Computes VMA allocator creation parameters, image/buffer VMA allocation
//! flags & memory property masks, `VulkanAlloc` flag mapping, and heap budget
//! accounting (while the raw C calls into `third_party/externals/vulkanmemoryallocator`
//! remain in the thin C++ bridge).

use crate::vk_types::{
    BufferUsage, ALLOC_PROP_DEDICATED_ALLOCATION, ALLOC_PROP_LAZY_ALLOCATION,
    ALLOC_PROP_PERSISTENTLY_MAPPED, ALLOC_PROP_PROTECTED, VK_API_VERSION_1_1,
    VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
    VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
    VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT, VK_MEMORY_PROPERTY_PROTECTED_BIT,
    VMA_ALLOCATION_CREATE_DEDICATED_MEMORY_BIT, VMA_ALLOCATION_CREATE_MAPPED_BIT,
    VMA_ALLOCATOR_CREATE_EXTERNALLY_SYNCHRONIZED_BIT,
    VMA_ALLOCATOR_CREATE_KHR_DEDICATED_ALLOCATION_BIT, VMA_MEMORY_USAGE_UNKNOWN,
    VMA_PREFERRED_LARGE_HEAP_BLOCK_SIZE, VULKAN_ALLOC_LAZILY_ALLOCATED_FLAG,
    VULKAN_ALLOC_MAPPABLE_FLAG, VULKAN_ALLOC_NONCOHERENT_FLAG,
};

/// Configuration parameters for `vmaCreateAllocator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct VmaAllocatorCreateConfig {
    pub flags: u32,
    pub preferred_large_heap_block_size: usize,
    pub vulkan_api_version: u32,
}

/// Computes `VmaAllocatorCreateInfo` scalar fields, matching `VulkanAMDMemoryAllocator::Make`.
#[inline]
pub const fn compute_allocator_create_config(thread_safe: bool) -> VmaAllocatorCreateConfig {
    let mut flags = VMA_ALLOCATOR_CREATE_KHR_DEDICATED_ALLOCATION_BIT;
    if !thread_safe {
        flags |= VMA_ALLOCATOR_CREATE_EXTERNALLY_SYNCHRONIZED_BIT;
    }
    VmaAllocatorCreateConfig {
        flags,
        preferred_large_heap_block_size: VMA_PREFERRED_LARGE_HEAP_BLOCK_SIZE,
        vulkan_api_version: VK_API_VERSION_1_1,
    }
}

/// Policy fields for `VmaAllocationCreateInfo`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct VmaAllocationPolicy {
    pub flags: u32,
    pub usage: u32,
    pub required_flags: u32,
    pub preferred_flags: u32,
    pub memory_type_bits: u32,
    pub priority: f32,
    pub min_alignment: u64,
}

/// Computes `VmaAllocationCreateInfo` policy for image memory allocation,
/// matching `VulkanAMDMemoryAllocator::allocateImageMemory`.
#[inline]
pub const fn compute_image_allocation_policy(
    allocation_property_flags: u32,
) -> VmaAllocationPolicy {
    let mut flags = 0u32;
    let mut required_flags = VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT;

    if (allocation_property_flags & ALLOC_PROP_DEDICATED_ALLOCATION) != 0 {
        flags |= VMA_ALLOCATION_CREATE_DEDICATED_MEMORY_BIT;
    }
    if (allocation_property_flags & ALLOC_PROP_LAZY_ALLOCATION) != 0 {
        required_flags |= VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT;
    }
    if (allocation_property_flags & ALLOC_PROP_PROTECTED) != 0 {
        required_flags |= VK_MEMORY_PROPERTY_PROTECTED_BIT;
    }

    VmaAllocationPolicy {
        flags,
        usage: VMA_MEMORY_USAGE_UNKNOWN,
        required_flags,
        preferred_flags: 0,
        memory_type_bits: 0,
        priority: 1.0,
        min_alignment: 0,
    }
}

/// Computes `VmaAllocationCreateInfo` policy for buffer memory allocation,
/// matching `VulkanAMDMemoryAllocator::allocateBufferMemory`.
#[inline]
pub fn compute_buffer_allocation_policy(
    usage: BufferUsage,
    allocation_property_flags: u32,
) -> VmaAllocationPolicy {
    let mut flags = 0u32;
    let (mut required_flags, mut preferred_flags) = match usage {
        BufferUsage::GpuOnly => (VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, 0),
        BufferUsage::CpuWritesGpuReads => (
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
        ),
        BufferUsage::TransfersFromCpuToGpu => (
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            0,
        ),
        BufferUsage::TransfersFromGpuToCpu => (
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
            VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
        ),
    };

    if (allocation_property_flags & ALLOC_PROP_DEDICATED_ALLOCATION) != 0 {
        flags |= VMA_ALLOCATION_CREATE_DEDICATED_MEMORY_BIT;
    }
    if (allocation_property_flags & ALLOC_PROP_LAZY_ALLOCATION) != 0
        && usage == BufferUsage::GpuOnly
    {
        preferred_flags |= VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT;
    }
    if (allocation_property_flags & ALLOC_PROP_PERSISTENTLY_MAPPED) != 0 {
        debug_assert!(usage != BufferUsage::GpuOnly);
        flags |= VMA_ALLOCATION_CREATE_MAPPED_BIT;
    }
    if (allocation_property_flags & ALLOC_PROP_PROTECTED) != 0 {
        required_flags |= VK_MEMORY_PROPERTY_PROTECTED_BIT;
    }

    VmaAllocationPolicy {
        flags,
        usage: VMA_MEMORY_USAGE_UNKNOWN,
        required_flags,
        preferred_flags,
        memory_type_bits: 0,
        priority: 1.0,
        min_alignment: 0,
    }
}

/// Translates `VkMemoryPropertyFlags` into `skgpu::VulkanAlloc::Flag` bits,
/// matching `VulkanAMDMemoryAllocator::getAllocInfo`.
#[inline]
pub const fn compute_vulkan_alloc_flags(mem_flags: u32) -> u32 {
    let mut flags = 0u32;
    if (mem_flags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) != 0 {
        flags |= VULKAN_ALLOC_MAPPABLE_FLAG;
    }
    if (mem_flags & VK_MEMORY_PROPERTY_HOST_COHERENT_BIT) == 0 {
        flags |= VULKAN_ALLOC_NONCOHERENT_FLAG;
    }
    if (mem_flags & VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT) != 0 {
        flags |= VULKAN_ALLOC_LAZILY_ALLOCATED_FLAG;
    }
    flags
}

/// Sums per-heap VMA block bytes and allocation bytes and clamps `used <= alloc`,
/// matching `VulkanAMDMemoryAllocator::totalAllocatedAndUsedMemory`.
#[inline]
pub fn compute_total_allocated_and_used_memory(
    heap_block_bytes: &[u64],
    heap_allocation_bytes: &[u64],
) -> (u64, u64) {
    let count = heap_block_bytes.len().min(heap_allocation_bytes.len());
    let mut total_alloc = 0u64;
    let mut total_used = 0u64;
    for i in 0..count {
        total_alloc = total_alloc.wrapping_add(heap_block_bytes[i]);
        total_used = total_used.wrapping_add(heap_allocation_bytes[i]);
    }
    if total_used > total_alloc {
        total_used = total_alloc;
    }
    (total_alloc, total_used)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocator_create_config_thread_safety() {
        let ts = compute_allocator_create_config(true);
        assert_eq!(ts.flags, VMA_ALLOCATOR_CREATE_KHR_DEDICATED_ALLOCATION_BIT);
        assert_eq!(ts.preferred_large_heap_block_size, 4 * 1024 * 1024);
        assert_eq!(ts.vulkan_api_version, VK_API_VERSION_1_1);

        let nts = compute_allocator_create_config(false);
        assert_eq!(
            nts.flags,
            VMA_ALLOCATOR_CREATE_KHR_DEDICATED_ALLOCATION_BIT
                | VMA_ALLOCATOR_CREATE_EXTERNALLY_SYNCHRONIZED_BIT
        );
    }

    #[test]
    fn image_allocation_policy_flags() {
        let base = compute_image_allocation_policy(0);
        assert_eq!(base.flags, 0);
        assert_eq!(base.usage, VMA_MEMORY_USAGE_UNKNOWN);
        assert_eq!(base.required_flags, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
        assert_eq!(base.preferred_flags, 0);
        assert_eq!(base.priority, 1.0);

        let all = compute_image_allocation_policy(
            ALLOC_PROP_DEDICATED_ALLOCATION | ALLOC_PROP_LAZY_ALLOCATION | ALLOC_PROP_PROTECTED,
        );
        assert_eq!(all.flags, VMA_ALLOCATION_CREATE_DEDICATED_MEMORY_BIT);
        assert_eq!(
            all.required_flags,
            VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT
                | VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT
                | VK_MEMORY_PROPERTY_PROTECTED_BIT
        );
    }

    #[test]
    fn buffer_allocation_policy_all_usages() {
        let gpu = compute_buffer_allocation_policy(
            BufferUsage::GpuOnly,
            ALLOC_PROP_LAZY_ALLOCATION | ALLOC_PROP_DEDICATED_ALLOCATION,
        );
        assert_eq!(gpu.flags, VMA_ALLOCATION_CREATE_DEDICATED_MEMORY_BIT);
        assert_eq!(gpu.required_flags, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
        assert_eq!(gpu.preferred_flags, VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT);

        let cpu_gpu = compute_buffer_allocation_policy(
            BufferUsage::CpuWritesGpuReads,
            ALLOC_PROP_PERSISTENTLY_MAPPED | ALLOC_PROP_LAZY_ALLOCATION,
        );
        assert_eq!(cpu_gpu.flags, VMA_ALLOCATION_CREATE_MAPPED_BIT);
        assert_eq!(
            cpu_gpu.required_flags,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT
        );
        // Lazy is ignored for non-GpuOnly buffers
        assert_eq!(cpu_gpu.preferred_flags, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);

        let c2g = compute_buffer_allocation_policy(
            BufferUsage::TransfersFromCpuToGpu,
            ALLOC_PROP_PROTECTED,
        );
        assert_eq!(
            c2g.required_flags,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT
                | VK_MEMORY_PROPERTY_PROTECTED_BIT
        );
        assert_eq!(c2g.preferred_flags, 0);

        let g2c = compute_buffer_allocation_policy(BufferUsage::TransfersFromGpuToCpu, 0);
        assert_eq!(g2c.required_flags, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT);
        assert_eq!(g2c.preferred_flags, VK_MEMORY_PROPERTY_HOST_CACHED_BIT);
    }

    #[test]
    fn vulkan_alloc_flags_translation() {
        assert_eq!(
            compute_vulkan_alloc_flags(VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT),
            VULKAN_ALLOC_NONCOHERENT_FLAG
        );
        assert_eq!(
            compute_vulkan_alloc_flags(
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT
            ),
            VULKAN_ALLOC_MAPPABLE_FLAG
        );
        assert_eq!(
            compute_vulkan_alloc_flags(
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT
            ),
            VULKAN_ALLOC_MAPPABLE_FLAG
                | VULKAN_ALLOC_NONCOHERENT_FLAG
                | VULKAN_ALLOC_LAZILY_ALLOCATED_FLAG
        );
    }

    #[test]
    fn total_allocated_and_used_clamping() {
        assert_eq!(
            compute_total_allocated_and_used_memory(&[1000, 2000], &[400, 500]),
            (3000, 900)
        );
        // Clamps when concurrent stats transiently report used > alloc
        assert_eq!(
            compute_total_allocated_and_used_memory(&[1000, 500], &[900, 800]),
            (1500, 1500)
        );
        assert_eq!(compute_total_allocated_and_used_memory(&[], &[]), (0, 0));
    }
}
