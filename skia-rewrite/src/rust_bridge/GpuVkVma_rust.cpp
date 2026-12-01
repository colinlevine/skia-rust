/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.3 (`skia-rs-gpu-vk-shared`).
//
// Replaces:
//   - src/gpu/vk/vulkanmemoryallocator/VulkanAMDMemoryAllocator.cpp
//
// Policy & flag selection live in safe Rust (`skia-rs-gpu-vk-shared::vma`);
// only direct calls into `third_party/externals/vulkanmemoryallocator` (`vma*`)
// remain in this bridge shim.

#include "src/gpu/vk/vulkanmemoryallocator/VulkanAMDMemoryAllocator.h"

#include "include/gpu/vk/VulkanBackendContext.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTo.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/vk/VulkanInterface.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/gpu/vk/vulkanmemoryallocator/VulkanMemoryAllocatorPriv.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <utility>

namespace {

struct FfiVmaAllocatorCreateConfig {
    uint32_t flags;
    size_t preferred_large_heap_block_size;
    uint32_t vulkan_api_version;
};

struct FfiVmaAllocationPolicy {
    uint32_t flags;
    uint32_t usage;
    uint32_t required_flags;
    uint32_t preferred_flags;
    uint32_t memory_type_bits;
    float priority;
    uint64_t min_alignment;
};

}  // namespace

extern "C" {

FfiVmaAllocatorCreateConfig skia_rs_vk_vma_allocator_create_config(bool thread_safe);
FfiVmaAllocationPolicy skia_rs_vk_vma_image_alloc_policy(uint32_t allocation_property_flags);
FfiVmaAllocationPolicy skia_rs_vk_vma_buffer_alloc_policy(uint32_t usage,
                                                          uint32_t allocation_property_flags);
uint32_t skia_rs_vk_vma_vulkan_alloc_flags(uint32_t vk_mem_property_flags);
void skia_rs_vk_vma_total_allocated_and_used(const uint64_t* heap_block_bytes,
                                             const uint64_t* heap_allocation_bytes,
                                             size_t heap_count,
                                             uint64_t* out_total_alloc,
                                             uint64_t* out_total_used);

}  // extern "C"

namespace skgpu {

sk_sp<VulkanMemoryAllocator> VulkanAMDMemoryAllocator::Make(VkInstance instance,
                                                            VkPhysicalDevice physicalDevice,
                                                            VkDevice device,
                                                            const VulkanExtensions* /*extensions*/,
                                                            const VulkanInterface* interface,
                                                            ThreadSafe threadSafe) {
#define SKGPU_COPY_FUNCTION(NAME) functions.vk##NAME = interface->fFunctions.f##NAME
#define SKGPU_COPY_FUNCTION_KHR(NAME) functions.vk##NAME##KHR = interface->fFunctions.f##NAME

    VmaVulkanFunctions functions;
    std::memset(&functions, 0, sizeof(VmaVulkanFunctions));

    functions.vkGetInstanceProcAddr = nullptr;
    functions.vkGetDeviceProcAddr = nullptr;
    SKGPU_COPY_FUNCTION(GetPhysicalDeviceProperties);
    SKGPU_COPY_FUNCTION(GetPhysicalDeviceMemoryProperties);
    SKGPU_COPY_FUNCTION(AllocateMemory);
    SKGPU_COPY_FUNCTION(FreeMemory);
    SKGPU_COPY_FUNCTION(MapMemory);
    SKGPU_COPY_FUNCTION(UnmapMemory);
    SKGPU_COPY_FUNCTION(FlushMappedMemoryRanges);
    SKGPU_COPY_FUNCTION(InvalidateMappedMemoryRanges);
    SKGPU_COPY_FUNCTION(BindBufferMemory);
    SKGPU_COPY_FUNCTION(BindImageMemory);
    SKGPU_COPY_FUNCTION(GetBufferMemoryRequirements);
    SKGPU_COPY_FUNCTION(GetImageMemoryRequirements);
    SKGPU_COPY_FUNCTION(CreateBuffer);
    SKGPU_COPY_FUNCTION(DestroyBuffer);
    SKGPU_COPY_FUNCTION(CreateImage);
    SKGPU_COPY_FUNCTION(DestroyImage);
    SKGPU_COPY_FUNCTION(CmdCopyBuffer);
    SKGPU_COPY_FUNCTION_KHR(GetBufferMemoryRequirements2);
    SKGPU_COPY_FUNCTION_KHR(GetImageMemoryRequirements2);
    SKGPU_COPY_FUNCTION_KHR(BindBufferMemory2);
    SKGPU_COPY_FUNCTION_KHR(BindImageMemory2);
    SKGPU_COPY_FUNCTION_KHR(GetPhysicalDeviceMemoryProperties2);
    SKGPU_COPY_FUNCTION_KHR(GetPhysicalDeviceProperties2);

#undef SKGPU_COPY_FUNCTION
#undef SKGPU_COPY_FUNCTION_KHR

    const FfiVmaAllocatorCreateConfig cfg =
            skia_rs_vk_vma_allocator_create_config(threadSafe == ThreadSafe::kYes);

    VmaAllocatorCreateInfo info;
    info.flags = cfg.flags;
    info.physicalDevice = physicalDevice;
    info.device = device;
    info.preferredLargeHeapBlockSize = cfg.preferred_large_heap_block_size;
    info.pAllocationCallbacks = nullptr;
    info.pDeviceMemoryCallbacks = nullptr;
    info.pHeapSizeLimit = nullptr;
    info.pVulkanFunctions = &functions;
    info.instance = instance;
    info.vulkanApiVersion = cfg.vulkan_api_version;
    info.pTypeExternalMemoryHandleTypes = nullptr;

    VmaAllocator allocator;
    vmaCreateAllocator(&info, &allocator);

    return sk_sp<VulkanAMDMemoryAllocator>(new VulkanAMDMemoryAllocator(allocator));
}

VulkanAMDMemoryAllocator::VulkanAMDMemoryAllocator(VmaAllocator allocator)
        : fAllocator(allocator) {}

VulkanAMDMemoryAllocator::~VulkanAMDMemoryAllocator() {
    vmaDestroyAllocator(fAllocator);
    fAllocator = VK_NULL_HANDLE;
}

static VmaAllocationCreateInfo to_vma_alloc_create_info(const FfiVmaAllocationPolicy& policy) {
    VmaAllocationCreateInfo info = {};
    info.flags = policy.flags;
    info.usage = static_cast<VmaMemoryUsage>(policy.usage);
    info.requiredFlags = policy.required_flags;
    info.preferredFlags = policy.preferred_flags;
    info.memoryTypeBits = policy.memory_type_bits;
    info.pool = VK_NULL_HANDLE;
    info.pUserData = nullptr;
    info.priority = policy.priority;
    info.minAlignment = policy.min_alignment;
    return info;
}

VkResult VulkanAMDMemoryAllocator::allocateImageMemory(VkImage image,
                                                       uint32_t allocationPropertyFlags,
                                                       skgpu::VulkanBackendMemory* backendMemory) {
    TRACE_EVENT0_ALWAYS("skia.gpu", TRACE_FUNC);
    const FfiVmaAllocationPolicy policy =
            skia_rs_vk_vma_image_alloc_policy(allocationPropertyFlags);
    VmaAllocationCreateInfo info = to_vma_alloc_create_info(policy);

    VmaAllocation allocation;
    VkResult result = vmaAllocateMemoryForImage(fAllocator, image, &info, &allocation, nullptr);
    if (VK_SUCCESS == result) {
        *backendMemory = reinterpret_cast<VulkanBackendMemory>(allocation);
    }
    return result;
}

VkResult VulkanAMDMemoryAllocator::allocateBufferMemory(VkBuffer buffer,
                                                        BufferUsage usage,
                                                        uint32_t allocationPropertyFlags,
                                                        skgpu::VulkanBackendMemory* backendMemory) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const FfiVmaAllocationPolicy policy = skia_rs_vk_vma_buffer_alloc_policy(
            static_cast<uint32_t>(usage), allocationPropertyFlags);
    VmaAllocationCreateInfo info = to_vma_alloc_create_info(policy);

    VmaAllocation allocation;
    VkResult result = vmaAllocateMemoryForBuffer(fAllocator, buffer, &info, &allocation, nullptr);
    if (VK_SUCCESS == result) {
        *backendMemory = reinterpret_cast<VulkanBackendMemory>(allocation);
    }
    return result;
}

void VulkanAMDMemoryAllocator::freeMemory(const VulkanBackendMemory& memoryHandle) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const VmaAllocation allocation = reinterpret_cast<VmaAllocation>(memoryHandle);
    vmaFreeMemory(fAllocator, allocation);
}

void VulkanAMDMemoryAllocator::getAllocInfo(const VulkanBackendMemory& memoryHandle,
                                            VulkanAlloc* alloc) const {
    const VmaAllocation allocation = reinterpret_cast<VmaAllocation>(memoryHandle);
    VmaAllocationInfo vmaInfo;
    vmaGetAllocationInfo(fAllocator, allocation, &vmaInfo);

    VkMemoryPropertyFlags memFlags;
    vmaGetMemoryTypeProperties(fAllocator, vmaInfo.memoryType, &memFlags);

    alloc->fMemory = vmaInfo.deviceMemory;
    alloc->fOffset = vmaInfo.offset;
    alloc->fSize = vmaInfo.size;
    alloc->fFlags = skia_rs_vk_vma_vulkan_alloc_flags(static_cast<uint32_t>(memFlags));
    alloc->fBackendMemory = memoryHandle;
}

VkResult VulkanAMDMemoryAllocator::mapMemory(const VulkanBackendMemory& memoryHandle, void** data) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const VmaAllocation allocation = reinterpret_cast<VmaAllocation>(memoryHandle);
    return vmaMapMemory(fAllocator, allocation, data);
}

void VulkanAMDMemoryAllocator::unmapMemory(const VulkanBackendMemory& memoryHandle) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const VmaAllocation allocation = reinterpret_cast<VmaAllocation>(memoryHandle);
    vmaUnmapMemory(fAllocator, allocation);
}

VkResult VulkanAMDMemoryAllocator::flushMemory(const VulkanBackendMemory& memoryHandle,
                                               VkDeviceSize offset,
                                               VkDeviceSize size) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const VmaAllocation allocation = reinterpret_cast<VmaAllocation>(memoryHandle);
    return vmaFlushAllocation(fAllocator, allocation, offset, size);
}

VkResult VulkanAMDMemoryAllocator::invalidateMemory(const VulkanBackendMemory& memoryHandle,
                                                    VkDeviceSize offset,
                                                    VkDeviceSize size) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const VmaAllocation allocation = reinterpret_cast<VmaAllocation>(memoryHandle);
    return vmaInvalidateAllocation(fAllocator, allocation, offset, size);
}

std::pair<uint64_t, uint64_t> VulkanAMDMemoryAllocator::totalAllocatedAndUsedMemory() const {
    const VkPhysicalDeviceMemoryProperties* physDevMemProps = nullptr;
    vmaGetMemoryProperties(fAllocator, &physDevMemProps);

    std::array<VmaBudget, VK_MAX_MEMORY_HEAPS> budgets;
    vmaGetHeapBudgets(fAllocator, budgets.data());

    const uint32_t heapCount = physDevMemProps->memoryHeapCount;
    std::array<uint64_t, VK_MAX_MEMORY_HEAPS> blockBytes = {};
    std::array<uint64_t, VK_MAX_MEMORY_HEAPS> allocBytes = {};
    for (uint32_t heapIndex = 0; heapIndex < heapCount; ++heapIndex) {
        blockBytes[heapIndex] = budgets[heapIndex].statistics.blockBytes;
        allocBytes[heapIndex] = budgets[heapIndex].statistics.allocationBytes;
    }

    uint64_t totalAllocMem = 0;
    uint64_t totalUsedMem = 0;
    skia_rs_vk_vma_total_allocated_and_used(
            blockBytes.data(), allocBytes.data(), heapCount, &totalAllocMem, &totalUsedMem);
    return {totalAllocMem, totalUsedMem};
}

namespace VulkanMemoryAllocators {

sk_sp<VulkanMemoryAllocator> Make(const skgpu::VulkanBackendContext& backendContext,
                                  ThreadSafe threadSafe) {
    SkASSERT(backendContext.fInstance != VK_NULL_HANDLE);
    SkASSERT(backendContext.fPhysicalDevice != VK_NULL_HANDLE);
    SkASSERT(backendContext.fDevice != VK_NULL_HANDLE);
    SkASSERT(backendContext.fQueue != VK_NULL_HANDLE);
    SkASSERT(backendContext.fGetProc);

    skgpu::VulkanExtensions ext;
    const skgpu::VulkanExtensions* extensions = &ext;
    if (backendContext.fVkExtensions) {
        extensions = backendContext.fVkExtensions;
    }

    sk_sp<const skgpu::VulkanInterface> interface =
            skgpu::MakeInterface(backendContext, extensions, nullptr, nullptr);
    if (!interface) {
        return nullptr;
    }

    return VulkanAMDMemoryAllocator::Make(backendContext.fInstance,
                                          backendContext.fPhysicalDevice,
                                          backendContext.fDevice,
                                          extensions,
                                          interface.get(),
                                          threadSafe);
}

}  // namespace VulkanMemoryAllocators
}  // namespace skgpu
