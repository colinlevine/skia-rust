//! Safe Rust implementation of `src/gpu/vk/VulkanMemory.cpp`.
//!
//! Handles buffer/image allocation property flag policy, noncoherent mapped
//! memory range alignment/rounding, and map/flush/invalidate eligibility rules.

use crate::vk_types::{
    BufferUsage, ALLOC_PROP_DEDICATED_ALLOCATION, ALLOC_PROP_LAZY_ALLOCATION, ALLOC_PROP_NONE,
    ALLOC_PROP_PERSISTENTLY_MAPPED, ALLOC_PROP_PROTECTED, VULKAN_ALLOC_MAPPABLE_FLAG,
    VULKAN_ALLOC_NONCOHERENT_FLAG,
};

/// Computed aligned range for `VkMappedMemoryRange`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NonCoherentMappedRange {
    pub offset: u64,
    pub size: u64,
}

/// Computes `VulkanMemoryAllocator::AllocationPropertyFlags` for buffer allocation,
/// matching `VulkanMemory::AllocBufferMemory`.
#[inline]
pub const fn alloc_buffer_memory_flags(
    usage: BufferUsage,
    is_protected: bool,
    should_persistently_map_cpu_to_gpu: bool,
) -> u32 {
    let mut prop_flags = match usage {
        BufferUsage::TransfersFromCpuToGpu => ALLOC_PROP_PERSISTENTLY_MAPPED,
        BufferUsage::CpuWritesGpuReads if should_persistently_map_cpu_to_gpu => {
            ALLOC_PROP_PERSISTENTLY_MAPPED
        }
        _ => ALLOC_PROP_NONE,
    };

    if is_protected {
        prop_flags |= ALLOC_PROP_PROTECTED;
    }

    prop_flags
}

/// Computes `VulkanMemoryAllocator::AllocationPropertyFlags` for image allocation,
/// matching `VulkanMemory::AllocImageMemory`.
#[inline]
pub const fn alloc_image_memory_flags(
    is_protected: bool,
    force_dedicated_memory: bool,
    use_lazy_allocation: bool,
) -> u32 {
    let mut prop_flags = if force_dedicated_memory {
        ALLOC_PROP_DEDICATED_ALLOCATION
    } else {
        ALLOC_PROP_NONE
    };

    if is_protected {
        prop_flags |= ALLOC_PROP_PROTECTED;
    }

    if use_lazy_allocation {
        // Lazy allocations always force dedicated allocation so they don't share
        // a memory block committed to real memory.
        prop_flags |= ALLOC_PROP_LAZY_ALLOCATION | ALLOC_PROP_DEDICATED_ALLOCATION;
    }

    prop_flags
}

/// Returns true if an allocation's flags permit mapping.
#[inline]
pub const fn is_alloc_mappable(alloc_flags: u32) -> bool {
    (alloc_flags & VULKAN_ALLOC_MAPPABLE_FLAG) != 0
}

/// Returns true if an allocation requires explicit flush/invalidate calls.
#[inline]
pub const fn is_alloc_noncoherent(alloc_flags: u32) -> bool {
    (alloc_flags & VULKAN_ALLOC_NONCOHERENT_FLAG) != 0
}

/// Aligns `(offset, size)` relative to `alloc_offset` to `alignment` (a power of two),
/// matching `VulkanMemory::GetNonCoherentMappedMemoryRange`.
#[inline]
pub fn compute_non_coherent_mapped_memory_range(
    alloc_offset: u64,
    alloc_size: u64,
    alloc_flags: u32,
    offset: u64,
    size: u64,
    alignment: u64,
) -> NonCoherentMappedRange {
    let _ = (alloc_size, alloc_flags);
    debug_assert!(is_alloc_noncoherent(alloc_flags));
    let mask = alignment.wrapping_sub(1);
    let mut aligned_offset = offset.wrapping_add(alloc_offset);
    let offset_diff = aligned_offset & mask;
    aligned_offset = aligned_offset.wrapping_sub(offset_diff);
    let aligned_size = size.wrapping_add(mask) & !mask;

    debug_assert!(aligned_offset >= alloc_offset);
    debug_assert!(aligned_offset + aligned_size <= alloc_offset + alloc_size);
    debug_assert!((aligned_offset & mask) == 0);
    debug_assert!(aligned_size > 0);
    debug_assert!((aligned_size & mask) == 0);

    NonCoherentMappedRange {
        offset: aligned_offset,
        size: aligned_size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_memory_flags_match_skia() {
        assert_eq!(
            alloc_buffer_memory_flags(BufferUsage::GpuOnly, false, true),
            ALLOC_PROP_NONE
        );
        assert_eq!(
            alloc_buffer_memory_flags(BufferUsage::GpuOnly, true, true),
            ALLOC_PROP_PROTECTED
        );
        assert_eq!(
            alloc_buffer_memory_flags(BufferUsage::CpuWritesGpuReads, false, false),
            ALLOC_PROP_NONE
        );
        assert_eq!(
            alloc_buffer_memory_flags(BufferUsage::CpuWritesGpuReads, false, true),
            ALLOC_PROP_PERSISTENTLY_MAPPED
        );
        assert_eq!(
            alloc_buffer_memory_flags(BufferUsage::TransfersFromCpuToGpu, false, false),
            ALLOC_PROP_PERSISTENTLY_MAPPED
        );
        assert_eq!(
            alloc_buffer_memory_flags(BufferUsage::TransfersFromCpuToGpu, true, false),
            ALLOC_PROP_PERSISTENTLY_MAPPED | ALLOC_PROP_PROTECTED
        );
        assert_eq!(
            alloc_buffer_memory_flags(BufferUsage::TransfersFromGpuToCpu, false, true),
            ALLOC_PROP_NONE
        );
    }

    #[test]
    fn image_memory_flags_match_skia() {
        assert_eq!(alloc_image_memory_flags(false, false, false), ALLOC_PROP_NONE);
        assert_eq!(
            alloc_image_memory_flags(false, true, false),
            ALLOC_PROP_DEDICATED_ALLOCATION
        );
        assert_eq!(
            alloc_image_memory_flags(true, false, false),
            ALLOC_PROP_PROTECTED
        );
        // Lazy allocation forces dedicated allocation
        assert_eq!(
            alloc_image_memory_flags(false, false, true),
            ALLOC_PROP_LAZY_ALLOCATION | ALLOC_PROP_DEDICATED_ALLOCATION
        );
        assert_eq!(
            alloc_image_memory_flags(true, true, true),
            ALLOC_PROP_PROTECTED | ALLOC_PROP_LAZY_ALLOCATION | ALLOC_PROP_DEDICATED_ALLOCATION
        );
    }

    #[test]
    fn noncoherent_range_alignment() {
        let r = compute_non_coherent_mapped_memory_range(
            256,
            1024,
            VULKAN_ALLOC_NONCOHERENT_FLAG,
            37,
            100,
            64,
        );
        // 256 + 37 = 293 -> aligned down to 256
        // 100 -> aligned up to 128
        assert_eq!(r, NonCoherentMappedRange { offset: 256, size: 128 });

        let r2 = compute_non_coherent_mapped_memory_range(
            0,
            512,
            VULKAN_ALLOC_NONCOHERENT_FLAG,
            128,
            256,
            128,
        );
        assert_eq!(r2, NonCoherentMappedRange { offset: 128, size: 256 });
    }

    #[test]
    fn flag_helpers() {
        assert!(is_alloc_mappable(VULKAN_ALLOC_MAPPABLE_FLAG));
        assert!(!is_alloc_mappable(VULKAN_ALLOC_NONCOHERENT_FLAG));
        assert!(is_alloc_noncoherent(VULKAN_ALLOC_NONCOHERENT_FLAG));
        assert!(!is_alloc_noncoherent(VULKAN_ALLOC_MAPPABLE_FLAG));
    }
}
