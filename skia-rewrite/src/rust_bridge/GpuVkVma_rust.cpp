/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-gpu-vk-shared::vma` -> header-only C++ VMA.

#include "src/gpu/vk/vulkanmemoryallocator/VulkanAMDMemoryAllocator.h"

#include "include/gpu/vk/VulkanBackendContext.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/private/SkAssert.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/vk/VulkanInterface.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/gpu/vk/vulkanmemoryallocator/VulkanMemoryAllocatorPriv.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"

#include <array>
#include <cstdint>
#include <cstring>
#include <utility>

namespace skgpu {

static VmaAllocationCreateInfo to_vma_alloc_info(const SkiaRsVkVmaAllocationPolicy& p) {
    VmaAllocationCreateInfo info = {};
    info.flags = p.flags;
    info.usage = static_cast<VmaMemoryUsage>(p.usage);
    info.requiredFlags = p.required_flags;
    info.preferredFlags = p.preferred_flags;
    info.memoryTypeBits = p.memory_type_bits;
    info.priority = p.priority;
    info.minAlignment = p.min_alignment;
    return info;
}

sk_sp<VulkanMemoryAllocator> VulkanAMDMemoryAllocator::Make(VkInstance instance,
                                                            VkPhysicalDevice physicalDevice,
                                                            VkDevice device,
                                                            const VulkanExtensions* /*extensions*/,
                                                            const VulkanInterface* interface,
                                                            ThreadSafe threadSafe) {
#define SKGPU_COPY_FN(NAME) functions.vk##NAME = interface->fFunctions.f##NAME
#define SKGPU_COPY_FN_KHR(NAME) functions.vk##NAME##KHR = interface->fFunctions.f##NAME
    VmaVulkanFunctions functions{};
    SKGPU_COPY_FN(GetPhysicalDeviceProperties);
    SKGPU_COPY_FN(GetPhysicalDeviceMemoryProperties);
    SKGPU_COPY_FN(AllocateMemory);
    SKGPU_COPY_FN(FreeMemory);
    SKGPU_COPY_FN(MapMemory);
    SKGPU_COPY_FN(UnmapMemory);
    SKGPU_COPY_FN(FlushMappedMemoryRanges);
    SKGPU_COPY_FN(InvalidateMappedMemoryRanges);
    SKGPU_COPY_FN(BindBufferMemory);
    SKGPU_COPY_FN(BindImageMemory);
    SKGPU_COPY_FN(GetBufferMemoryRequirements);
    SKGPU_COPY_FN(GetImageMemoryRequirements);
    SKGPU_COPY_FN(CreateBuffer);
    SKGPU_COPY_FN(DestroyBuffer);
    SKGPU_COPY_FN(CreateImage);
    SKGPU_COPY_FN(DestroyImage);
    SKGPU_COPY_FN(CmdCopyBuffer);
    SKGPU_COPY_FN_KHR(GetBufferMemoryRequirements2);
    SKGPU_COPY_FN_KHR(GetImageMemoryRequirements2);
    SKGPU_COPY_FN_KHR(BindBufferMemory2);
    SKGPU_COPY_FN_KHR(BindImageMemory2);
    SKGPU_COPY_FN_KHR(GetPhysicalDeviceMemoryProperties2);
    SKGPU_COPY_FN_KHR(GetPhysicalDeviceProperties2);
#undef SKGPU_COPY_FN
#undef SKGPU_COPY_FN_KHR

    const SkiaRsVkVmaAllocatorCreateConfig cfg =
            skia_rs_vk_vma_allocator_create_config(threadSafe == ThreadSafe::kYes);
    VmaAllocatorCreateInfo info{};
    info.flags = cfg.flags;
    info.physicalDevice = physicalDevice;
    info.device = device;
    info.preferredLargeHeapBlockSize = cfg.preferred_large_heap_block_size;
    info.pVulkanFunctions = &functions;
    info.instance = instance;
    info.vulkanApiVersion = cfg.vulkan_api_version;

    VmaAllocator allocator;
    vmaCreateAllocator(&info, &allocator);
    return sk_sp<VulkanAMDMemoryAllocator>(new VulkanAMDMemoryAllocator(allocator));
}

VulkanAMDMemoryAllocator::VulkanAMDMemoryAllocator(VmaAllocator allocator) : fAllocator(allocator) {}

VulkanAMDMemoryAllocator::~VulkanAMDMemoryAllocator() {
    vmaDestroyAllocator(fAllocator);
    fAllocator = VK_NULL_HANDLE;
}

VkResult VulkanAMDMemoryAllocator::allocateImageMemory(VkImage image,
                                                       uint32_t allocationPropertyFlags,
                                                       skgpu::VulkanBackendMemory* backendMemory) {
    TRACE_EVENT0_ALWAYS("skia.gpu", TRACE_FUNC);
    VmaAllocationCreateInfo info = to_vma_alloc_info(
            skia_rs_vk_vma_image_alloc_policy(allocationPropertyFlags));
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
    VmaAllocationCreateInfo info = to_vma_alloc_info(skia_rs_vk_vma_buffer_alloc_policy(
            static_cast<uint32_t>(usage), allocationPropertyFlags));
    VmaAllocation allocation;
    VkResult result = vmaAllocateMemoryForBuffer(fAllocator, buffer, &info, &allocation, nullptr);
    if (VK_SUCCESS == result) {
        *backendMemory = reinterpret_cast<VulkanBackendMemory>(allocation);
    }
    return result;
}

void VulkanAMDMemoryAllocator::freeMemory(const VulkanBackendMemory& memoryHandle) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    vmaFreeMemory(fAllocator, reinterpret_cast<VmaAllocation>(memoryHandle));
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
    return vmaMapMemory(fAllocator, reinterpret_cast<VmaAllocation>(memoryHandle), data);
}

void VulkanAMDMemoryAllocator::unmapMemory(const VulkanBackendMemory& memoryHandle) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    vmaUnmapMemory(fAllocator, reinterpret_cast<VmaAllocation>(memoryHandle));
}

VkResult VulkanAMDMemoryAllocator::flushMemory(const VulkanBackendMemory& memoryHandle,
                                               VkDeviceSize offset,
                                               VkDeviceSize size) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    return vmaFlushAllocation(fAllocator, reinterpret_cast<VmaAllocation>(memoryHandle), offset, size);
}

VkResult VulkanAMDMemoryAllocator::invalidateMemory(const VulkanBackendMemory& memoryHandle,
                                                    VkDeviceSize offset,
                                                    VkDeviceSize size) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    return vmaInvalidateAllocation(
            fAllocator, reinterpret_cast<VmaAllocation>(memoryHandle), offset, size);
}

std::pair<uint64_t, uint64_t> VulkanAMDMemoryAllocator::totalAllocatedAndUsedMemory() const {
    const VkPhysicalDeviceMemoryProperties* props = nullptr;
    vmaGetMemoryProperties(fAllocator, &props);
    std::array<VmaBudget, VK_MAX_MEMORY_HEAPS> budgets;
    vmaGetHeapBudgets(fAllocator, budgets.data());

    const uint32_t heapCount = props->memoryHeapCount;
    std::array<uint64_t, VK_MAX_MEMORY_HEAPS> blockBytes{}, allocBytes{};
    for (uint32_t i = 0; i < heapCount; ++i) {
        blockBytes[i] = budgets[i].statistics.blockBytes;
        allocBytes[i] = budgets[i].statistics.allocationBytes;
    }
    uint64_t totalAlloc = 0, totalUsed = 0;
    skia_rs_vk_vma_total_allocated_and_used(
            blockBytes.data(), allocBytes.data(), heapCount, &totalAlloc, &totalUsed);
    return {totalAlloc, totalUsed};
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
    const skgpu::VulkanExtensions* extensions =
            backendContext.fVkExtensions ? backendContext.fVkExtensions : &ext;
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
