/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.3 (`skia-rs-gpu-vk-shared`).
//
// Replaces:
//   - src/gpu/vk/VulkanExtensions.cpp
//   - src/gpu/vk/VulkanInterface.cpp
//   - src/gpu/vk/VulkanMemory.cpp
//   - src/gpu/vk/VulkanMutableTextureState.cpp
//   - src/gpu/vk/VulkanUtilsPriv.cpp
//
// Companion bridge files:
//   - GpuVkPreferredFeatures_rust.cpp -> src/gpu/vk/VulkanPreferredFeatures.cpp
//   - GpuVkVma_rust.cpp               -> src/gpu/vk/vulkanmemoryallocator/VulkanAMDMemoryAllocator.cpp

#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/vk/VulkanBackendContext.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/gpu/vk/VulkanMemoryAllocator.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/gpu/MutableTextureStatePriv.h"
#include "src/gpu/vk/VulkanInterface.h"
#include "src/gpu/vk/VulkanMemory.h"
#include "src/gpu/vk/VulkanMutableTextureStatePriv.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"

#include <cinttypes>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace {

struct FfiVkInterfaceExtFlags {
    bool has_create_renderpass2;
    bool has_extended_dynamic_state;
    bool has_extended_dynamic_state2;
    bool has_vertex_input_dynamic_state;
    bool has_device_fault;
    bool has_host_image_copy;
    bool has_android_ahb_v2;
};

struct FfiVkProcRequest {
    uint16_t slot;
    uint8_t scope;
    uint8_t _pad;
    const char* name;
};

struct FfiVulkanMutableTextureState {
    int32_t image_layout;
    uint32_t queue_family_index;
};

struct FfiDriverVersion {
    uint32_t major;
    uint32_t minor;
};

struct FfiResolvedApiVersions {
    uint32_t instance_version;
    uint32_t phys_dev_version;
    bool valid;
};

struct FfiResolvedYcbcrFlags {
    uint32_t chroma_filter;
    bool sampler_filter_must_match_chroma_filter;
    bool supports_linear_filter;
    bool debug_features_valid;
};

using VkExtEmitCb = void (*)(void* ctx, const char* name, size_t name_len, uint32_t spec_version);

constexpr size_t kVkProcSlotCount = 174;

}  // namespace

extern "C" {

// VulkanExtensions
void skia_rs_vk_extensions_merge(const char* const* existing_names,
                                 const uint32_t* existing_versions,
                                 size_t existing_count,
                                 const char* const* inst_names,
                                 size_t inst_count,
                                 const char* const* dev_names,
                                 size_t dev_count,
                                 VkExtEmitCb emit_cb,
                                 void* emit_ctx);
void skia_rs_vk_extensions_apply_spec_versions(const char* const* sorted_names,
                                               uint32_t* out_versions,
                                               size_t count,
                                               const char* const* avail_names,
                                               const uint32_t* avail_versions,
                                               size_t avail_count);
bool skia_rs_vk_extensions_has_extension(const char* const* sorted_names,
                                         const uint32_t* sorted_versions,
                                         size_t count,
                                         const char* ext_name,
                                         uint32_t min_version);

// VulkanInterface
size_t skia_rs_vk_interface_build_proc_plan(uint32_t instance_version,
                                            uint32_t physical_device_version,
                                            const FfiVkInterfaceExtFlags* ext_flags,
                                            bool is_android,
                                            FfiVkProcRequest* out_reqs,
                                            size_t out_cap);
bool skia_rs_vk_interface_validate(uint32_t instance_version,
                                   uint32_t physical_device_version,
                                   const FfiVkInterfaceExtFlags* ext_flags,
                                   bool is_android,
                                   const bool* loaded_slots,
                                   size_t loaded_count,
                                   int32_t* out_missing_slot);

// VulkanMemory
uint32_t skia_rs_vk_memory_alloc_buffer_flags(uint32_t usage,
                                              bool is_protected,
                                              bool should_persistently_map_cpu_to_gpu);
uint32_t skia_rs_vk_memory_alloc_image_flags(bool is_protected,
                                             bool force_dedicated_memory,
                                             bool use_lazy_allocation);
bool skia_rs_vk_memory_is_mappable(uint32_t alloc_flags);
bool skia_rs_vk_memory_is_noncoherent(uint32_t alloc_flags);
void skia_rs_vk_memory_non_coherent_range(uint64_t alloc_offset,
                                          uint64_t alloc_size,
                                          uint32_t alloc_flags,
                                          uint64_t offset,
                                          uint64_t size,
                                          uint64_t alignment,
                                          uint64_t* out_offset,
                                          uint64_t* out_size);

// VulkanMutableTextureState
FfiVulkanMutableTextureState skia_rs_vk_mutable_texture_state_init(int32_t image_layout,
                                                                   uint32_t queue_family_index);
int32_t skia_rs_vk_mutable_texture_state_get_layout(const FfiVulkanMutableTextureState* state);
void skia_rs_vk_mutable_texture_state_set_layout(FfiVulkanMutableTextureState* state,
                                                 int32_t layout);
uint32_t skia_rs_vk_mutable_texture_state_get_queue_family(
        const FfiVulkanMutableTextureState* state);
void skia_rs_vk_mutable_texture_state_set_queue_family(FfiVulkanMutableTextureState* state,
                                                       uint32_t queue_family_index);

// VulkanUtilsPriv
FfiDriverVersion skia_rs_vk_parse_driver_version(uint32_t driver_id, uint32_t driver_version);
FfiResolvedApiVersions skia_rs_vk_resolve_make_interface_versions(uint32_t raw_instance_version,
                                                                  uint32_t raw_phys_dev_version,
                                                                  uint32_t max_api_version);
FfiResolvedYcbcrFlags skia_rs_vk_resolve_ycbcr_conversion_flags(
        uint32_t format,
        uint32_t x_chroma_offset,
        uint32_t y_chroma_offset,
        uint32_t chroma_filter,
        uint32_t force_explicit_reconstruction,
        uint32_t format_features);
bool skia_rs_vk_ycbcr_required_sampler_filter(uint32_t chroma_filter,
                                              bool sampler_filter_must_match_chroma_filter,
                                              bool supports_linear_filter,
                                              uint32_t* out_filter);
uint32_t skia_rs_vk_ahb_ycbcr_chroma_filter(uint32_t format_features);
bool skia_rs_vk_ahb_select_memory_type(uint32_t memory_type_bits,
                                       const uint32_t* memory_type_property_flags,
                                       size_t memory_type_count,
                                       uint32_t* out_type_index);
size_t skia_rs_vk_device_lost_message(uint32_t kind,
                                      int32_t vk_result,
                                      uint8_t* out_buf,
                                      size_t out_cap);

}  // extern "C"

namespace skgpu {

// ============================================================================
// 1. VulkanExtensions
// ============================================================================

static void emit_vk_ext_entry(void* ctx,
                              const char* name,
                              size_t name_len,
                              uint32_t spec_version) {
    auto* arr = static_cast<skia_private::TArray<VulkanExtensions::Info>*>(ctx);
    VulkanExtensions::Info& info = arr->push_back();
    info.fName.set(name, name_len);
    info.fSpecVersion = spec_version;
}

void VulkanExtensions::init(VulkanGetProc getProc,
                            VkInstance instance,
                            VkPhysicalDevice physDev,
                            uint32_t instanceExtensionCount,
                            const char* const* instanceExtensions,
                            uint32_t deviceExtensionCount,
                            const char* const* deviceExtensions) {
    std::vector<const char*> existingNames;
    std::vector<uint32_t> existingVersions;
    existingNames.reserve(fExtensions.size());
    existingVersions.reserve(fExtensions.size());
    for (int i = 0; i < fExtensions.size(); ++i) {
        existingNames.push_back(fExtensions[i].fName.c_str());
        existingVersions.push_back(fExtensions[i].fSpecVersion);
    }

    skia_private::TArray<Info> merged;
    skia_rs_vk_extensions_merge(existingNames.data(),
                                existingVersions.data(),
                                existingNames.size(),
                                instanceExtensions,
                                instanceExtensionCount,
                                deviceExtensions,
                                deviceExtensionCount,
                                &emit_vk_ext_entry,
                                &merged);
    fExtensions = std::move(merged);
    this->getSpecVersions(std::move(getProc), instance, physDev);
}

#define GET_PROC(F, inst) \
    PFN_vk##F grVk##F = reinterpret_cast<PFN_vk##F>(getProc("vk" #F, inst, VK_NULL_HANDLE))

void VulkanExtensions::getSpecVersions(const VulkanGetProc& getProc,
                                       VkInstance instance,
                                       VkPhysicalDevice physDevice) {
    if (instance == VK_NULL_HANDLE) {
        return;
    }
    GET_PROC(EnumerateInstanceExtensionProperties, VK_NULL_HANDLE);
    SkASSERT(grVkEnumerateInstanceExtensionProperties);

    std::vector<const char*> sortedNames;
    std::vector<uint32_t> versions;
    sortedNames.reserve(fExtensions.size());
    versions.reserve(fExtensions.size());
    for (int i = 0; i < fExtensions.size(); ++i) {
        sortedNames.push_back(fExtensions[i].fName.c_str());
        versions.push_back(fExtensions[i].fSpecVersion);
    }

    auto applyAvailable = [&](const VkExtensionProperties* props, uint32_t propCount) {
        if (propCount == 0 || sortedNames.empty()) {
            return;
        }
        std::vector<const char*> availNames(propCount);
        std::vector<uint32_t> availVers(propCount);
        for (uint32_t i = 0; i < propCount; ++i) {
            availNames[i] = props[i].extensionName;
            availVers[i] = props[i].specVersion;
        }
        skia_rs_vk_extensions_apply_spec_versions(sortedNames.data(),
                                                  versions.data(),
                                                  sortedNames.size(),
                                                  availNames.data(),
                                                  availVers.data(),
                                                  propCount);
        for (int i = 0; i < fExtensions.size(); ++i) {
            fExtensions[i].fSpecVersion = versions[i];
        }
    };

    VkResult res;
    uint32_t extensionCount = 0;
    res = grVkEnumerateInstanceExtensionProperties(nullptr, &extensionCount, nullptr);
    if (VK_SUCCESS != res) {
        return;
    }
    std::vector<VkExtensionProperties> extensions(extensionCount);
    res = grVkEnumerateInstanceExtensionProperties(nullptr, &extensionCount, extensions.data());
    if (VK_SUCCESS != res) {
        return;
    }
    applyAvailable(extensions.data(), extensionCount);

    if (physDevice == VK_NULL_HANDLE) {
        return;
    }
    GET_PROC(EnumerateDeviceExtensionProperties, instance);
    SkASSERT(grVkEnumerateDeviceExtensionProperties);

    extensionCount = 0;
    res = grVkEnumerateDeviceExtensionProperties(physDevice, nullptr, &extensionCount, nullptr);
    if (VK_SUCCESS != res) {
        return;
    }
    extensions.resize(extensionCount);
    res = grVkEnumerateDeviceExtensionProperties(
            physDevice, nullptr, &extensionCount, extensions.data());
    if (VK_SUCCESS != res) {
        return;
    }
    applyAvailable(extensions.data(), extensionCount);
}

#undef GET_PROC

bool VulkanExtensions::hasExtension(const char ext[], uint32_t minVersion) const {
    if (fExtensions.empty()) {
        return false;
    }
    std::vector<const char*> names;
    std::vector<uint32_t> versions;
    names.reserve(fExtensions.size());
    versions.reserve(fExtensions.size());
    for (int i = 0; i < fExtensions.size(); ++i) {
        names.push_back(fExtensions[i].fName.c_str());
        versions.push_back(fExtensions[i].fSpecVersion);
    }
    return skia_rs_vk_extensions_has_extension(
            names.data(), versions.data(), names.size(), ext, minVersion);
}

// ============================================================================
// 2. VulkanInterface
// ============================================================================

namespace {

FfiVkInterfaceExtFlags collect_interface_ext_flags(const VulkanExtensions* extensions) {
    FfiVkInterfaceExtFlags flags = {};
    if (!extensions) {
        return flags;
    }
    flags.has_create_renderpass2 =
            extensions->hasExtension(VK_KHR_CREATE_RENDERPASS_2_EXTENSION_NAME, 1);
    flags.has_extended_dynamic_state =
            extensions->hasExtension(VK_EXT_EXTENDED_DYNAMIC_STATE_EXTENSION_NAME, 1);
    flags.has_extended_dynamic_state2 =
            extensions->hasExtension(VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXTENSION_NAME, 1);
    flags.has_vertex_input_dynamic_state =
            extensions->hasExtension(VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXTENSION_NAME, 1);
    flags.has_device_fault = extensions->hasExtension(VK_EXT_DEVICE_FAULT_EXTENSION_NAME, 1);
    flags.has_host_image_copy = extensions->hasExtension(VK_EXT_HOST_IMAGE_COPY_EXTENSION_NAME, 1);
#ifdef SK_BUILD_FOR_ANDROID
    flags.has_android_ahb_v2 = extensions->hasExtension(
            VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME, 2);
#endif
    return flags;
}

#define SET_SLOT(IDX, FIELD, TYPE)                            \
    case IDX:                                                 \
        fn.f##FIELD = reinterpret_cast<PFN_vk##TYPE>(rawPtr); \
        break;

void assign_proc_slot(VulkanInterface::Functions& fn, uint16_t slot, PFN_vkVoidFunction rawPtr) {
    switch (slot) {
        SET_SLOT(0, CreateInstance, CreateInstance)
        SET_SLOT(1, EnumerateInstanceExtensionProperties, EnumerateInstanceExtensionProperties)
        SET_SLOT(2, EnumerateInstanceLayerProperties, EnumerateInstanceLayerProperties)
        SET_SLOT(3, EnumeratePhysicalDevices, EnumeratePhysicalDevices)
        SET_SLOT(4, GetPhysicalDeviceFeatures, GetPhysicalDeviceFeatures)
        SET_SLOT(5, GetPhysicalDeviceFormatProperties, GetPhysicalDeviceFormatProperties)
        SET_SLOT(6,
                 GetPhysicalDeviceImageFormatProperties,
                 GetPhysicalDeviceImageFormatProperties)
        SET_SLOT(7, GetPhysicalDeviceProperties, GetPhysicalDeviceProperties)
        SET_SLOT(8, GetPhysicalDeviceQueueFamilyProperties, GetPhysicalDeviceQueueFamilyProperties)
        SET_SLOT(9, GetPhysicalDeviceMemoryProperties, GetPhysicalDeviceMemoryProperties)
        SET_SLOT(10,
                 GetPhysicalDeviceSparseImageFormatProperties,
                 GetPhysicalDeviceSparseImageFormatProperties)
        SET_SLOT(11, DestroyInstance, DestroyInstance)
        SET_SLOT(12, CreateDevice, CreateDevice)
        SET_SLOT(13, DestroyDevice, DestroyDevice)
        SET_SLOT(14, EnumerateDeviceExtensionProperties, EnumerateDeviceExtensionProperties)
        SET_SLOT(15, EnumerateDeviceLayerProperties, EnumerateDeviceLayerProperties)
        SET_SLOT(16, GetDeviceQueue, GetDeviceQueue)
        SET_SLOT(17, QueueSubmit, QueueSubmit)
        SET_SLOT(18, QueueWaitIdle, QueueWaitIdle)
        SET_SLOT(19, DeviceWaitIdle, DeviceWaitIdle)
        SET_SLOT(20, AllocateMemory, AllocateMemory)
        SET_SLOT(21, FreeMemory, FreeMemory)
        SET_SLOT(22, MapMemory, MapMemory)
        SET_SLOT(23, UnmapMemory, UnmapMemory)
        SET_SLOT(24, FlushMappedMemoryRanges, FlushMappedMemoryRanges)
        SET_SLOT(25, InvalidateMappedMemoryRanges, InvalidateMappedMemoryRanges)
        SET_SLOT(26, GetDeviceMemoryCommitment, GetDeviceMemoryCommitment)
        SET_SLOT(27, BindBufferMemory, BindBufferMemory)
        SET_SLOT(28, BindImageMemory, BindImageMemory)
        SET_SLOT(29, GetBufferMemoryRequirements, GetBufferMemoryRequirements)
        SET_SLOT(30, GetImageMemoryRequirements, GetImageMemoryRequirements)
        SET_SLOT(31, GetImageSparseMemoryRequirements, GetImageSparseMemoryRequirements)
        SET_SLOT(32, QueueBindSparse, QueueBindSparse)
        SET_SLOT(33, CreateFence, CreateFence)
        SET_SLOT(34, DestroyFence, DestroyFence)
        SET_SLOT(35, ResetFences, ResetFences)
        SET_SLOT(36, GetFenceStatus, GetFenceStatus)
        SET_SLOT(37, WaitForFences, WaitForFences)
        SET_SLOT(38, CreateSemaphore, CreateSemaphore)
        SET_SLOT(39, DestroySemaphore, DestroySemaphore)
        SET_SLOT(40, CreateEvent, CreateEvent)
        SET_SLOT(41, DestroyEvent, DestroyEvent)
        SET_SLOT(42, GetEventStatus, GetEventStatus)
        SET_SLOT(43, SetEvent, SetEvent)
        SET_SLOT(44, ResetEvent, ResetEvent)
        SET_SLOT(45, CreateQueryPool, CreateQueryPool)
        SET_SLOT(46, DestroyQueryPool, DestroyQueryPool)
        SET_SLOT(47, GetQueryPoolResults, GetQueryPoolResults)
        SET_SLOT(48, CreateBuffer, CreateBuffer)
        SET_SLOT(49, DestroyBuffer, DestroyBuffer)
        SET_SLOT(50, CreateBufferView, CreateBufferView)
        SET_SLOT(51, DestroyBufferView, DestroyBufferView)
        SET_SLOT(52, CreateImage, CreateImage)
        SET_SLOT(53, DestroyImage, DestroyImage)
        SET_SLOT(54, GetImageSubresourceLayout, GetImageSubresourceLayout)
        SET_SLOT(55, CreateImageView, CreateImageView)
        SET_SLOT(56, DestroyImageView, DestroyImageView)
        SET_SLOT(57, CreateShaderModule, CreateShaderModule)
        SET_SLOT(58, DestroyShaderModule, DestroyShaderModule)
        SET_SLOT(59, CreatePipelineCache, CreatePipelineCache)
        SET_SLOT(60, DestroyPipelineCache, DestroyPipelineCache)
        SET_SLOT(61, GetPipelineCacheData, GetPipelineCacheData)
        SET_SLOT(62, MergePipelineCaches, MergePipelineCaches)
        SET_SLOT(63, CreateGraphicsPipelines, CreateGraphicsPipelines)
        SET_SLOT(64, CreateComputePipelines, CreateComputePipelines)
        SET_SLOT(65, DestroyPipeline, DestroyPipeline)
        SET_SLOT(66, CreatePipelineLayout, CreatePipelineLayout)
        SET_SLOT(67, DestroyPipelineLayout, DestroyPipelineLayout)
        SET_SLOT(68, CreateSampler, CreateSampler)
        SET_SLOT(69, DestroySampler, DestroySampler)
        SET_SLOT(70, CreateDescriptorSetLayout, CreateDescriptorSetLayout)
        SET_SLOT(71, DestroyDescriptorSetLayout, DestroyDescriptorSetLayout)
        SET_SLOT(72, CreateDescriptorPool, CreateDescriptorPool)
        SET_SLOT(73, DestroyDescriptorPool, DestroyDescriptorPool)
        SET_SLOT(74, ResetDescriptorPool, ResetDescriptorPool)
        SET_SLOT(75, AllocateDescriptorSets, AllocateDescriptorSets)
        SET_SLOT(76, FreeDescriptorSets, FreeDescriptorSets)
        SET_SLOT(77, UpdateDescriptorSets, UpdateDescriptorSets)
        SET_SLOT(78, CreateFramebuffer, CreateFramebuffer)
        SET_SLOT(79, DestroyFramebuffer, DestroyFramebuffer)
        SET_SLOT(80, CreateRenderPass, CreateRenderPass)
        SET_SLOT(81, DestroyRenderPass, DestroyRenderPass)
        SET_SLOT(82, GetRenderAreaGranularity, GetRenderAreaGranularity)
        SET_SLOT(83, CreateCommandPool, CreateCommandPool)
        SET_SLOT(84, DestroyCommandPool, DestroyCommandPool)
        SET_SLOT(85, ResetCommandPool, ResetCommandPool)
        SET_SLOT(86, AllocateCommandBuffers, AllocateCommandBuffers)
        SET_SLOT(87, FreeCommandBuffers, FreeCommandBuffers)
        SET_SLOT(88, BeginCommandBuffer, BeginCommandBuffer)
        SET_SLOT(89, EndCommandBuffer, EndCommandBuffer)
        SET_SLOT(90, ResetCommandBuffer, ResetCommandBuffer)
        SET_SLOT(91, CmdBindPipeline, CmdBindPipeline)
        SET_SLOT(92, CmdSetViewport, CmdSetViewport)
        SET_SLOT(93, CmdSetScissor, CmdSetScissor)
        SET_SLOT(94, CmdSetLineWidth, CmdSetLineWidth)
        SET_SLOT(95, CmdSetDepthBias, CmdSetDepthBias)
        SET_SLOT(96, CmdSetBlendConstants, CmdSetBlendConstants)
        SET_SLOT(97, CmdSetDepthBounds, CmdSetDepthBounds)
        SET_SLOT(98, CmdSetStencilCompareMask, CmdSetStencilCompareMask)
        SET_SLOT(99, CmdSetStencilWriteMask, CmdSetStencilWriteMask)
        SET_SLOT(100, CmdSetStencilReference, CmdSetStencilReference)
        SET_SLOT(101, CmdBindDescriptorSets, CmdBindDescriptorSets)
        SET_SLOT(102, CmdBindIndexBuffer, CmdBindIndexBuffer)
        SET_SLOT(103, CmdBindVertexBuffers, CmdBindVertexBuffers)
        SET_SLOT(104, CmdDraw, CmdDraw)
        SET_SLOT(105, CmdDrawIndexed, CmdDrawIndexed)
        SET_SLOT(106, CmdDrawIndirect, CmdDrawIndirect)
        SET_SLOT(107, CmdDrawIndexedIndirect, CmdDrawIndexedIndirect)
        SET_SLOT(108, CmdDispatch, CmdDispatch)
        SET_SLOT(109, CmdDispatchIndirect, CmdDispatchIndirect)
        SET_SLOT(110, CmdCopyBuffer, CmdCopyBuffer)
        SET_SLOT(111, CmdCopyImage, CmdCopyImage)
        SET_SLOT(112, CmdBlitImage, CmdBlitImage)
        SET_SLOT(113, CmdCopyBufferToImage, CmdCopyBufferToImage)
        SET_SLOT(114, CmdCopyImageToBuffer, CmdCopyImageToBuffer)
        SET_SLOT(115, CmdUpdateBuffer, CmdUpdateBuffer)
        SET_SLOT(116, CmdFillBuffer, CmdFillBuffer)
        SET_SLOT(117, CmdClearColorImage, CmdClearColorImage)
        SET_SLOT(118, CmdClearDepthStencilImage, CmdClearDepthStencilImage)
        SET_SLOT(119, CmdClearAttachments, CmdClearAttachments)
        SET_SLOT(120, CmdResolveImage, CmdResolveImage)
        SET_SLOT(121, CmdSetEvent, CmdSetEvent)
        SET_SLOT(122, CmdResetEvent, CmdResetEvent)
        SET_SLOT(123, CmdWaitEvents, CmdWaitEvents)
        SET_SLOT(124, CmdPipelineBarrier, CmdPipelineBarrier)
        SET_SLOT(125, CmdBeginQuery, CmdBeginQuery)
        SET_SLOT(126, CmdEndQuery, CmdEndQuery)
        SET_SLOT(127, CmdResetQueryPool, CmdResetQueryPool)
        SET_SLOT(128, CmdWriteTimestamp, CmdWriteTimestamp)
        SET_SLOT(129, CmdCopyQueryPoolResults, CmdCopyQueryPoolResults)
        SET_SLOT(130, CmdPushConstants, CmdPushConstants)
        SET_SLOT(131, CmdBeginRenderPass, CmdBeginRenderPass)
        SET_SLOT(132, CmdNextSubpass, CmdNextSubpass)
        SET_SLOT(133, CmdEndRenderPass, CmdEndRenderPass)
        SET_SLOT(134, CmdExecuteCommands, CmdExecuteCommands)
        SET_SLOT(135, GetPhysicalDeviceFeatures2, GetPhysicalDeviceFeatures2)
        SET_SLOT(136, GetPhysicalDeviceProperties2, GetPhysicalDeviceProperties2)
        SET_SLOT(137, GetPhysicalDeviceFormatProperties2, GetPhysicalDeviceFormatProperties2)
        SET_SLOT(138,
                 GetPhysicalDeviceImageFormatProperties2,
                 GetPhysicalDeviceImageFormatProperties2)
        SET_SLOT(139,
                 GetPhysicalDeviceQueueFamilyProperties2,
                 GetPhysicalDeviceQueueFamilyProperties2)
        SET_SLOT(140, GetPhysicalDeviceMemoryProperties2, GetPhysicalDeviceMemoryProperties2)
        SET_SLOT(141,
                 GetPhysicalDeviceSparseImageFormatProperties2,
                 GetPhysicalDeviceSparseImageFormatProperties2)
        SET_SLOT(142, GetImageMemoryRequirements2, GetImageMemoryRequirements2)
        SET_SLOT(143, GetBufferMemoryRequirements2, GetBufferMemoryRequirements2)
        SET_SLOT(144, GetImageSparseMemoryRequirements2, GetImageSparseMemoryRequirements2)
        SET_SLOT(145, BindBufferMemory2, BindBufferMemory2)
        SET_SLOT(146, BindImageMemory2, BindImageMemory2)
        SET_SLOT(147, TrimCommandPool, TrimCommandPool)
        SET_SLOT(148, GetDescriptorSetLayoutSupport, GetDescriptorSetLayoutSupport)
        SET_SLOT(149,
                 GetPhysicalDeviceExternalBufferProperties,
                 GetPhysicalDeviceExternalBufferProperties)
        SET_SLOT(150, CreateSamplerYcbcrConversion, CreateSamplerYcbcrConversion)
        SET_SLOT(151, DestroySamplerYcbcrConversion, DestroySamplerYcbcrConversion)
        SET_SLOT(152, CreateRenderPass2, CreateRenderPass2)
        SET_SLOT(153, CmdBindVertexBuffers2, CmdBindVertexBuffers2)
        SET_SLOT(154, CmdSetCullMode, CmdSetCullMode)
        SET_SLOT(155, CmdSetDepthBoundsTestEnable, CmdSetDepthBoundsTestEnable)
        SET_SLOT(156, CmdSetDepthCompareOp, CmdSetDepthCompareOp)
        SET_SLOT(157, CmdSetDepthTestEnable, CmdSetDepthTestEnable)
        SET_SLOT(158, CmdSetDepthWriteEnable, CmdSetDepthWriteEnable)
        SET_SLOT(159, CmdSetFrontFace, CmdSetFrontFace)
        SET_SLOT(160, CmdSetPrimitiveTopology, CmdSetPrimitiveTopology)
        SET_SLOT(161, CmdSetScissorWithCount, CmdSetScissorWithCount)
        SET_SLOT(162, CmdSetStencilOp, CmdSetStencilOp)
        SET_SLOT(163, CmdSetStencilTestEnable, CmdSetStencilTestEnable)
        SET_SLOT(164, CmdSetViewportWithCount, CmdSetViewportWithCount)
        SET_SLOT(165, CmdSetDepthBiasEnable, CmdSetDepthBiasEnable)
        SET_SLOT(166, CmdSetPrimitiveRestartEnable, CmdSetPrimitiveRestartEnable)
        SET_SLOT(167, CmdSetRasterizerDiscardEnable, CmdSetRasterizerDiscardEnable)
        SET_SLOT(168, CmdSetVertexInput, CmdSetVertexInputEXT)
        SET_SLOT(169, GetDeviceFaultInfo, GetDeviceFaultInfoEXT)
        SET_SLOT(170, TransitionImageLayout, TransitionImageLayout)
        SET_SLOT(171, CopyMemoryToImage, CopyMemoryToImage)
#ifdef SK_BUILD_FOR_ANDROID
        SET_SLOT(172,
                 GetAndroidHardwareBufferProperties,
                 GetAndroidHardwareBufferPropertiesANDROID)
        SET_SLOT(173, GetMemoryAndroidHardwareBuffer, GetMemoryAndroidHardwareBufferANDROID)
#endif
        default:
            break;
    }
}

#undef SET_SLOT

void collect_loaded_slots(const VulkanInterface::Functions& fn, bool out[kVkProcSlotCount]) {
    std::memset(out, 0, kVkProcSlotCount * sizeof(bool));
    out[0] = fn.fCreateInstance != nullptr;
    out[1] = fn.fEnumerateInstanceExtensionProperties != nullptr;
    out[2] = fn.fEnumerateInstanceLayerProperties != nullptr;
    out[3] = fn.fEnumeratePhysicalDevices != nullptr;
    out[4] = fn.fGetPhysicalDeviceFeatures != nullptr;
    out[5] = fn.fGetPhysicalDeviceFormatProperties != nullptr;
    out[6] = fn.fGetPhysicalDeviceImageFormatProperties != nullptr;
    out[7] = fn.fGetPhysicalDeviceProperties != nullptr;
    out[8] = fn.fGetPhysicalDeviceQueueFamilyProperties != nullptr;
    out[9] = fn.fGetPhysicalDeviceMemoryProperties != nullptr;
    out[10] = fn.fGetPhysicalDeviceSparseImageFormatProperties != nullptr;
    out[11] = fn.fDestroyInstance != nullptr;
    out[12] = fn.fCreateDevice != nullptr;
    out[13] = fn.fDestroyDevice != nullptr;
    out[14] = fn.fEnumerateDeviceExtensionProperties != nullptr;
    out[15] = fn.fEnumerateDeviceLayerProperties != nullptr;
    out[16] = fn.fGetDeviceQueue != nullptr;
    out[17] = fn.fQueueSubmit != nullptr;
    out[18] = fn.fQueueWaitIdle != nullptr;
    out[19] = fn.fDeviceWaitIdle != nullptr;
    out[20] = fn.fAllocateMemory != nullptr;
    out[21] = fn.fFreeMemory != nullptr;
    out[22] = fn.fMapMemory != nullptr;
    out[23] = fn.fUnmapMemory != nullptr;
    out[24] = fn.fFlushMappedMemoryRanges != nullptr;
    out[25] = fn.fInvalidateMappedMemoryRanges != nullptr;
    out[26] = fn.fGetDeviceMemoryCommitment != nullptr;
    out[27] = fn.fBindBufferMemory != nullptr;
    out[28] = fn.fBindImageMemory != nullptr;
    out[29] = fn.fGetBufferMemoryRequirements != nullptr;
    out[30] = fn.fGetImageMemoryRequirements != nullptr;
    out[31] = fn.fGetImageSparseMemoryRequirements != nullptr;
    out[32] = fn.fQueueBindSparse != nullptr;
    out[33] = fn.fCreateFence != nullptr;
    out[34] = fn.fDestroyFence != nullptr;
    out[35] = fn.fResetFences != nullptr;
    out[36] = fn.fGetFenceStatus != nullptr;
    out[37] = fn.fWaitForFences != nullptr;
    out[38] = fn.fCreateSemaphore != nullptr;
    out[39] = fn.fDestroySemaphore != nullptr;
    out[40] = fn.fCreateEvent != nullptr;
    out[41] = fn.fDestroyEvent != nullptr;
    out[42] = fn.fGetEventStatus != nullptr;
    out[43] = fn.fSetEvent != nullptr;
    out[44] = fn.fResetEvent != nullptr;
    out[45] = fn.fCreateQueryPool != nullptr;
    out[46] = fn.fDestroyQueryPool != nullptr;
    out[47] = fn.fGetQueryPoolResults != nullptr;
    out[48] = fn.fCreateBuffer != nullptr;
    out[49] = fn.fDestroyBuffer != nullptr;
    out[50] = fn.fCreateBufferView != nullptr;
    out[51] = fn.fDestroyBufferView != nullptr;
    out[52] = fn.fCreateImage != nullptr;
    out[53] = fn.fDestroyImage != nullptr;
    out[54] = fn.fGetImageSubresourceLayout != nullptr;
    out[55] = fn.fCreateImageView != nullptr;
    out[56] = fn.fDestroyImageView != nullptr;
    out[57] = fn.fCreateShaderModule != nullptr;
    out[58] = fn.fDestroyShaderModule != nullptr;
    out[59] = fn.fCreatePipelineCache != nullptr;
    out[60] = fn.fDestroyPipelineCache != nullptr;
    out[61] = fn.fGetPipelineCacheData != nullptr;
    out[62] = fn.fMergePipelineCaches != nullptr;
    out[63] = fn.fCreateGraphicsPipelines != nullptr;
    out[64] = fn.fCreateComputePipelines != nullptr;
    out[65] = fn.fDestroyPipeline != nullptr;
    out[66] = fn.fCreatePipelineLayout != nullptr;
    out[67] = fn.fDestroyPipelineLayout != nullptr;
    out[68] = fn.fCreateSampler != nullptr;
    out[69] = fn.fDestroySampler != nullptr;
    out[70] = fn.fCreateDescriptorSetLayout != nullptr;
    out[71] = fn.fDestroyDescriptorSetLayout != nullptr;
    out[72] = fn.fCreateDescriptorPool != nullptr;
    out[73] = fn.fDestroyDescriptorPool != nullptr;
    out[74] = fn.fResetDescriptorPool != nullptr;
    out[75] = fn.fAllocateDescriptorSets != nullptr;
    out[76] = fn.fFreeDescriptorSets != nullptr;
    out[77] = fn.fUpdateDescriptorSets != nullptr;
    out[78] = fn.fCreateFramebuffer != nullptr;
    out[79] = fn.fDestroyFramebuffer != nullptr;
    out[80] = fn.fCreateRenderPass != nullptr;
    out[81] = fn.fDestroyRenderPass != nullptr;
    out[82] = fn.fGetRenderAreaGranularity != nullptr;
    out[83] = fn.fCreateCommandPool != nullptr;
    out[84] = fn.fDestroyCommandPool != nullptr;
    out[85] = fn.fResetCommandPool != nullptr;
    out[86] = fn.fAllocateCommandBuffers != nullptr;
    out[87] = fn.fFreeCommandBuffers != nullptr;
    out[88] = fn.fBeginCommandBuffer != nullptr;
    out[89] = fn.fEndCommandBuffer != nullptr;
    out[90] = fn.fResetCommandBuffer != nullptr;
    out[91] = fn.fCmdBindPipeline != nullptr;
    out[92] = fn.fCmdSetViewport != nullptr;
    out[93] = fn.fCmdSetScissor != nullptr;
    out[94] = fn.fCmdSetLineWidth != nullptr;
    out[95] = fn.fCmdSetDepthBias != nullptr;
    out[96] = fn.fCmdSetBlendConstants != nullptr;
    out[97] = fn.fCmdSetDepthBounds != nullptr;
    out[98] = fn.fCmdSetStencilCompareMask != nullptr;
    out[99] = fn.fCmdSetStencilWriteMask != nullptr;
    out[100] = fn.fCmdSetStencilReference != nullptr;
    out[101] = fn.fCmdBindDescriptorSets != nullptr;
    out[102] = fn.fCmdBindIndexBuffer != nullptr;
    out[103] = fn.fCmdBindVertexBuffers != nullptr;
    out[104] = fn.fCmdDraw != nullptr;
    out[105] = fn.fCmdDrawIndexed != nullptr;
    out[106] = fn.fCmdDrawIndirect != nullptr;
    out[107] = fn.fCmdDrawIndexedIndirect != nullptr;
    out[108] = fn.fCmdDispatch != nullptr;
    out[109] = fn.fCmdDispatchIndirect != nullptr;
    out[110] = fn.fCmdCopyBuffer != nullptr;
    out[111] = fn.fCmdCopyImage != nullptr;
    out[112] = fn.fCmdBlitImage != nullptr;
    out[113] = fn.fCmdCopyBufferToImage != nullptr;
    out[114] = fn.fCmdCopyImageToBuffer != nullptr;
    out[115] = fn.fCmdUpdateBuffer != nullptr;
    out[116] = fn.fCmdFillBuffer != nullptr;
    out[117] = fn.fCmdClearColorImage != nullptr;
    out[118] = fn.fCmdClearDepthStencilImage != nullptr;
    out[119] = fn.fCmdClearAttachments != nullptr;
    out[120] = fn.fCmdResolveImage != nullptr;
    out[121] = fn.fCmdSetEvent != nullptr;
    out[122] = fn.fCmdResetEvent != nullptr;
    out[123] = fn.fCmdWaitEvents != nullptr;
    out[124] = fn.fCmdPipelineBarrier != nullptr;
    out[125] = fn.fCmdBeginQuery != nullptr;
    out[126] = fn.fCmdEndQuery != nullptr;
    out[127] = fn.fCmdResetQueryPool != nullptr;
    out[128] = fn.fCmdWriteTimestamp != nullptr;
    out[129] = fn.fCmdCopyQueryPoolResults != nullptr;
    out[130] = fn.fCmdPushConstants != nullptr;
    out[131] = fn.fCmdBeginRenderPass != nullptr;
    out[132] = fn.fCmdNextSubpass != nullptr;
    out[133] = fn.fCmdEndRenderPass != nullptr;
    out[134] = fn.fCmdExecuteCommands != nullptr;
    out[135] = fn.fGetPhysicalDeviceFeatures2 != nullptr;
    out[136] = fn.fGetPhysicalDeviceProperties2 != nullptr;
    out[137] = fn.fGetPhysicalDeviceFormatProperties2 != nullptr;
    out[138] = fn.fGetPhysicalDeviceImageFormatProperties2 != nullptr;
    out[139] = fn.fGetPhysicalDeviceQueueFamilyProperties2 != nullptr;
    out[140] = fn.fGetPhysicalDeviceMemoryProperties2 != nullptr;
    out[141] = fn.fGetPhysicalDeviceSparseImageFormatProperties2 != nullptr;
    out[142] = fn.fGetImageMemoryRequirements2 != nullptr;
    out[143] = fn.fGetBufferMemoryRequirements2 != nullptr;
    out[144] = fn.fGetImageSparseMemoryRequirements2 != nullptr;
    out[145] = fn.fBindBufferMemory2 != nullptr;
    out[146] = fn.fBindImageMemory2 != nullptr;
    out[147] = fn.fTrimCommandPool != nullptr;
    out[148] = fn.fGetDescriptorSetLayoutSupport != nullptr;
    out[149] = fn.fGetPhysicalDeviceExternalBufferProperties != nullptr;
    out[150] = fn.fCreateSamplerYcbcrConversion != nullptr;
    out[151] = fn.fDestroySamplerYcbcrConversion != nullptr;
    out[152] = fn.fCreateRenderPass2 != nullptr;
    out[153] = fn.fCmdBindVertexBuffers2 != nullptr;
    out[154] = fn.fCmdSetCullMode != nullptr;
    out[155] = fn.fCmdSetDepthBoundsTestEnable != nullptr;
    out[156] = fn.fCmdSetDepthCompareOp != nullptr;
    out[157] = fn.fCmdSetDepthTestEnable != nullptr;
    out[158] = fn.fCmdSetDepthWriteEnable != nullptr;
    out[159] = fn.fCmdSetFrontFace != nullptr;
    out[160] = fn.fCmdSetPrimitiveTopology != nullptr;
    out[161] = fn.fCmdSetScissorWithCount != nullptr;
    out[162] = fn.fCmdSetStencilOp != nullptr;
    out[163] = fn.fCmdSetStencilTestEnable != nullptr;
    out[164] = fn.fCmdSetViewportWithCount != nullptr;
    out[165] = fn.fCmdSetDepthBiasEnable != nullptr;
    out[166] = fn.fCmdSetPrimitiveRestartEnable != nullptr;
    out[167] = fn.fCmdSetRasterizerDiscardEnable != nullptr;
    out[168] = fn.fCmdSetVertexInput != nullptr;
    out[169] = fn.fGetDeviceFaultInfo != nullptr;
    out[170] = fn.fTransitionImageLayout != nullptr;
    out[171] = fn.fCopyMemoryToImage != nullptr;
#ifdef SK_BUILD_FOR_ANDROID
    out[172] = fn.fGetAndroidHardwareBufferProperties != nullptr;
    out[173] = fn.fGetMemoryAndroidHardwareBuffer != nullptr;
#endif
}

}  // namespace

VulkanInterface::VulkanInterface(VulkanGetProc getProc,
                                 VkInstance instance,
                                 VkDevice device,
                                 uint32_t instanceVersion,
                                 uint32_t physicalDeviceVersion,
                                 const VulkanExtensions* extensions) {
    if (getProc == nullptr) {
        return;
    }
    SkASSERT(extensions);

    const FfiVkInterfaceExtFlags extFlags = collect_interface_ext_flags(extensions);
#ifdef SK_BUILD_FOR_ANDROID
    constexpr bool kIsAndroid = true;
#else
    constexpr bool kIsAndroid = false;
#endif

    FfiVkProcRequest plan[kVkProcSlotCount];
    const size_t count = skia_rs_vk_interface_build_proc_plan(
            instanceVersion, physicalDeviceVersion, &extFlags, kIsAndroid, plan, kVkProcSlotCount);
    SkASSERT(count <= kVkProcSlotCount);

    for (size_t i = 0; i < count; ++i) {
        VkInstance reqInst = (plan[i].scope == 1) ? instance : VK_NULL_HANDLE;
        VkDevice reqDev = (plan[i].scope == 2) ? device : VK_NULL_HANDLE;
        PFN_vkVoidFunction fn = getProc(plan[i].name, reqInst, reqDev);
        assign_proc_slot(fFunctions, plan[i].slot, fn);
    }
}

bool VulkanInterface::validate(uint32_t instanceVersion,
                               uint32_t physicalDeviceVersion,
                               const VulkanExtensions* extensions) const {
    const FfiVkInterfaceExtFlags extFlags = collect_interface_ext_flags(extensions);
#ifdef SK_BUILD_FOR_ANDROID
    constexpr bool kIsAndroid = true;
#else
    constexpr bool kIsAndroid = false;
#endif
    bool loaded[kVkProcSlotCount];
    collect_loaded_slots(fFunctions, loaded);

    int32_t missingSlot = -1;
    const bool ok = skia_rs_vk_interface_validate(instanceVersion,
                                                  physicalDeviceVersion,
                                                  &extFlags,
                                                  kIsAndroid,
                                                  loaded,
                                                  kVkProcSlotCount,
                                                  &missingSlot);
#ifdef SK_DEBUG
    if (!ok) {
        SkDebugf("%s:%d VulkanInterface::validate() failed (slot %d).\n",
                 __FILE__,
                 __LINE__,
                 missingSlot);
    }
#endif
    return ok;
}

// ============================================================================
// 3. VulkanMemory
// ============================================================================

namespace VulkanMemory {

using BufferUsage = VulkanMemoryAllocator::BufferUsage;

bool AllocBufferMemory(VulkanMemoryAllocator* allocator,
                       VkBuffer buffer,
                       skgpu::Protected isProtected,
                       BufferUsage usage,
                       bool shouldPersistentlyMapCpuToGpu,
                       const std::function<CheckResult>& checkResult,
                       VulkanAlloc* alloc) {
    VulkanBackendMemory memory = 0;
    const uint32_t propFlags = skia_rs_vk_memory_alloc_buffer_flags(
            static_cast<uint32_t>(usage),
            isProtected == Protected::kYes,
            shouldPersistentlyMapCpuToGpu);

    VkResult result = allocator->allocateBufferMemory(buffer, usage, propFlags, &memory);
    if (!checkResult(result)) {
        return false;
    }
    allocator->getAllocInfo(memory, alloc);
    return true;
}

void FreeBufferMemory(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc) {
    SkASSERT(alloc.fBackendMemory);
    allocator->freeMemory(alloc.fBackendMemory);
}

bool AllocImageMemory(VulkanMemoryAllocator* allocator,
                      VkImage image,
                      Protected isProtected,
                      bool forceDedicatedMemory,
                      bool useLazyAllocation,
                      const std::function<CheckResult>& checkResult,
                      VulkanAlloc* alloc) {
    VulkanBackendMemory memory = 0;
    const uint32_t propFlags = skia_rs_vk_memory_alloc_image_flags(
            isProtected == Protected::kYes, forceDedicatedMemory, useLazyAllocation);

    VkResult result = allocator->allocateImageMemory(image, propFlags, &memory);
    if (!checkResult(result)) {
        return false;
    }
    allocator->getAllocInfo(memory, alloc);
    return true;
}

void FreeImageMemory(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc) {
    SkASSERT(alloc.fBackendMemory);
    allocator->freeMemory(alloc.fBackendMemory);
}

void* MapAlloc(VulkanMemoryAllocator* allocator,
               const VulkanAlloc& alloc,
               const std::function<CheckResult>& checkResult) {
    SkASSERT(skia_rs_vk_memory_is_mappable(alloc.fFlags));
    SkASSERT(alloc.fBackendMemory);
    void* mapPtr = nullptr;
    VkResult result = allocator->mapMemory(alloc.fBackendMemory, &mapPtr);
    if (!checkResult(result)) {
        return nullptr;
    }
    return mapPtr;
}

void UnmapAlloc(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc) {
    SkASSERT(alloc.fBackendMemory);
    allocator->unmapMemory(alloc.fBackendMemory);
}

void GetNonCoherentMappedMemoryRange(const VulkanAlloc& alloc,
                                     VkDeviceSize offset,
                                     VkDeviceSize size,
                                     VkDeviceSize alignment,
                                     VkMappedMemoryRange* range) {
    SkASSERT(skia_rs_vk_memory_is_noncoherent(alloc.fFlags));
    uint64_t outOffset = 0;
    uint64_t outSize = 0;
    skia_rs_vk_memory_non_coherent_range(
            alloc.fOffset, alloc.fSize, alloc.fFlags, offset, size, alignment, &outOffset, &outSize);

    std::memset(range, 0, sizeof(VkMappedMemoryRange));
    range->sType = VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE;
    range->memory = alloc.fMemory;
    range->offset = outOffset;
    range->size = outSize;
}

void FlushMappedAlloc(VulkanMemoryAllocator* allocator,
                      const VulkanAlloc& alloc,
                      VkDeviceSize offset,
                      VkDeviceSize size,
                      const std::function<CheckResult>& checkResult) {
    if (skia_rs_vk_memory_is_noncoherent(alloc.fFlags)) {
        SkASSERT(offset == 0);
        SkASSERT(size <= alloc.fSize);
        SkASSERT(alloc.fBackendMemory);
        VkResult result = allocator->flushMemory(alloc.fBackendMemory, offset, size);
        checkResult(result);
    }
}

void InvalidateMappedAlloc(VulkanMemoryAllocator* allocator,
                           const VulkanAlloc& alloc,
                           VkDeviceSize offset,
                           VkDeviceSize size,
                           const std::function<CheckResult>& checkResult) {
    if (skia_rs_vk_memory_is_noncoherent(alloc.fFlags)) {
        SkASSERT(offset == 0);
        SkASSERT(size <= alloc.fSize);
        SkASSERT(alloc.fBackendMemory);
        VkResult result = allocator->invalidateMemory(alloc.fBackendMemory, offset, size);
        checkResult(result);
    }
}

}  // namespace VulkanMemory

// ============================================================================
// 4. VulkanMutableTextureState
// ============================================================================

namespace MutableTextureStates {

class VulkanMutableTextureState : public MutableTextureStateData {
public:
    VulkanMutableTextureState(VkImageLayout layout, uint32_t queueFamilyIndex)
            : fState(skia_rs_vk_mutable_texture_state_init(static_cast<int32_t>(layout),
                                                           queueFamilyIndex)) {}

#if defined(SK_DEBUG)
    BackendApi type() const override { return BackendApi::kVulkan; }
#endif

    void copyTo(AnyStateData& formatData) const override {
        formatData.emplace<VulkanMutableTextureState>(
                static_cast<VkImageLayout>(skia_rs_vk_mutable_texture_state_get_layout(&fState)),
                skia_rs_vk_mutable_texture_state_get_queue_family(&fState));
    }

    FfiVulkanMutableTextureState fState;
};

static const VulkanMutableTextureState* get_and_cast_data(const MutableTextureState& mts) {
    auto data = skgpu::MutableTextureStatePriv::GetStateData(mts);
    SkASSERT(!data || data->type() == BackendApi::kVulkan);
    return static_cast<const VulkanMutableTextureState*>(data);
}

static const VulkanMutableTextureState* get_and_cast_data(const MutableTextureState* mts) {
    auto data = skgpu::MutableTextureStatePriv::GetStateData(mts);
    SkASSERT(!data || data->type() == BackendApi::kVulkan);
    return static_cast<const VulkanMutableTextureState*>(data);
}

static VulkanMutableTextureState* get_and_cast_data(MutableTextureState* mts) {
    auto data = skgpu::MutableTextureStatePriv::GetStateData(mts);
    SkASSERT(!data || data->type() == BackendApi::kVulkan);
    return static_cast<VulkanMutableTextureState*>(data);
}

MutableTextureState MakeVulkan(VkImageLayout layout, uint32_t queueFamilyIndex) {
    return MutableTextureStatePriv::MakeMutableTextureState(
            BackendApi::kVulkan, VulkanMutableTextureState(layout, queueFamilyIndex));
}

VkImageLayout GetVkImageLayout(const MutableTextureState& state) {
    SkASSERT(state.backend() == BackendApi::kVulkan);
    return static_cast<VkImageLayout>(
            skia_rs_vk_mutable_texture_state_get_layout(&get_and_cast_data(state)->fState));
}

VkImageLayout GetVkImageLayout(const MutableTextureState* state) {
    SkASSERT(state);
    SkASSERT(state->backend() == BackendApi::kVulkan);
    return static_cast<VkImageLayout>(
            skia_rs_vk_mutable_texture_state_get_layout(&get_and_cast_data(state)->fState));
}

void SetVkImageLayout(MutableTextureState* state, VkImageLayout layout) {
    SkASSERT(state->backend() == BackendApi::kVulkan);
    skia_rs_vk_mutable_texture_state_set_layout(&get_and_cast_data(state)->fState,
                                                static_cast<int32_t>(layout));
}

uint32_t GetVkQueueFamilyIndex(const MutableTextureState& state) {
    SkASSERT(state.backend() == BackendApi::kVulkan);
    return skia_rs_vk_mutable_texture_state_get_queue_family(&get_and_cast_data(state)->fState);
}

uint32_t GetVkQueueFamilyIndex(const MutableTextureState* state) {
    SkASSERT(state);
    SkASSERT(state->backend() == BackendApi::kVulkan);
    return skia_rs_vk_mutable_texture_state_get_queue_family(&get_and_cast_data(state)->fState);
}

void SetVkQueueFamilyIndex(MutableTextureState* state, uint32_t queueFamilyIndex) {
    SkASSERT(state->backend() == BackendApi::kVulkan);
    skia_rs_vk_mutable_texture_state_set_queue_family(&get_and_cast_data(state)->fState,
                                                      queueFamilyIndex);
}

}  // namespace MutableTextureStates

// ============================================================================
// 5. VulkanUtilsPriv
// ============================================================================

#define SHARED_GR_VULKAN_CALL(IFACE, X) (IFACE)->fFunctions.f##X

DriverVersion ParseVulkanDriverVersion(VkDriverId driverId, uint32_t driverVersion) {
    FfiDriverVersion v =
            skia_rs_vk_parse_driver_version(static_cast<uint32_t>(driverId), driverVersion);
    return DriverVersion(static_cast<int>(v.major), static_cast<int>(v.minor));
}

#ifdef SK_BUILD_FOR_ANDROID

void GetYcbcrConversionInfoFromFormatProps(
        VulkanYcbcrConversionInfo* outConversionInfo,
        const VkAndroidHardwareBufferFormatPropertiesANDROID& formatProps) {
    VkFilter chromaFilter =
            static_cast<VkFilter>(skia_rs_vk_ahb_ycbcr_chroma_filter(formatProps.formatFeatures));

    *outConversionInfo = VulkanYcbcrConversionInfo(formatProps.externalFormat,
                                                   formatProps.suggestedYcbcrModel,
                                                   formatProps.suggestedYcbcrRange,
                                                   formatProps.suggestedXChromaOffset,
                                                   formatProps.suggestedYChromaOffset,
                                                   chromaFilter,
                                                   /*forceExplicitReconstruction=*/VK_FALSE,
                                                   formatProps.samplerYcbcrConversionComponents,
                                                   formatProps.formatFeatures);
}

bool GetAHardwareBufferProperties(
        VkAndroidHardwareBufferFormatPropertiesANDROID* outHwbFormatProps,
        VkAndroidHardwareBufferPropertiesANDROID* outHwbProps,
        const skgpu::VulkanInterface* interface,
        const AHardwareBuffer* hwBuffer,
        VkDevice device) {
    outHwbFormatProps->sType =
            VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_FORMAT_PROPERTIES_ANDROID;
    outHwbFormatProps->pNext = nullptr;

    outHwbProps->sType = VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_PROPERTIES_ANDROID;
    outHwbProps->pNext = outHwbFormatProps;

    VkResult result = SHARED_GR_VULKAN_CALL(
            interface, GetAndroidHardwareBufferProperties(device, hwBuffer, outHwbProps));
    if (result != VK_SUCCESS) {
        SKIA_LOG_E("Failed to get AndroidHardwareBufferProperties (result:%d)", result);
#if __ANDROID_API__ >= 26
        AHardwareBuffer_Desc hwbDesc;
        AHardwareBuffer_describe(hwBuffer, &hwbDesc);
        SKIA_LOG_E("^ %" PRIu32 "x%" PRIu32 " AHB -- format:%" PRIu32 ", usage:%" PRIu64
                   ", layers:%" PRIu32,
                   hwbDesc.width,
                   hwbDesc.height,
                   hwbDesc.format,
                   hwbDesc.usage,
                   hwbDesc.layers);
#endif
        return false;
    }
    return true;
}

bool AllocateAndBindImageMemory(skgpu::VulkanAlloc* outVulkanAlloc,
                                VkImage image,
                                const VkPhysicalDeviceMemoryProperties2& phyDevMemProps,
                                const VkAndroidHardwareBufferPropertiesANDROID& hwbProps,
                                AHardwareBuffer* hardwareBuffer,
                                const skgpu::VulkanInterface* interface,
                                VkDevice device) {
    const VkPhysicalDeviceMemoryProperties& pdmp = phyDevMemProps.memoryProperties;
    uint32_t propFlags[VK_MAX_MEMORY_TYPES];
    const uint32_t memTypeCnt = pdmp.memoryTypeCount;
    for (uint32_t i = 0; i < memTypeCnt; ++i) {
        propFlags[i] = pdmp.memoryTypes[i].propertyFlags;
    }

    uint32_t typeIndex = 0;
    if (!skia_rs_vk_ahb_select_memory_type(
                hwbProps.memoryTypeBits, propFlags, memTypeCnt, &typeIndex)) {
        SKIA_LOG_E("Failed to find compatible memory type for AHB. memoryTypeBits: 0x%x",
                   hwbProps.memoryTypeBits);
        return false;
    }

    VkImportAndroidHardwareBufferInfoANDROID hwbImportInfo;
    hwbImportInfo.sType = VK_STRUCTURE_TYPE_IMPORT_ANDROID_HARDWARE_BUFFER_INFO_ANDROID;
    hwbImportInfo.pNext = nullptr;
    hwbImportInfo.buffer = hardwareBuffer;

    VkMemoryDedicatedAllocateInfo dedicatedAllocInfo;
    dedicatedAllocInfo.sType = VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO;
    dedicatedAllocInfo.pNext = &hwbImportInfo;
    dedicatedAllocInfo.image = image;
    dedicatedAllocInfo.buffer = VK_NULL_HANDLE;

    VkMemoryAllocateInfo allocInfo = {
            VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO,
            &dedicatedAllocInfo,
            hwbProps.allocationSize,
            typeIndex,
    };

    VkDeviceMemory memory;
    VkResult result = SHARED_GR_VULKAN_CALL(
            interface, AllocateMemory(device, &allocInfo, nullptr, &memory));
    if (result != VK_SUCCESS) {
        SKIA_LOG_E("Failed to allocate device memory for AHB (result:%d)", result);
        return false;
    }

    VkBindImageMemoryInfo bindImageInfo;
    bindImageInfo.sType = VK_STRUCTURE_TYPE_BIND_IMAGE_MEMORY_INFO;
    bindImageInfo.pNext = nullptr;
    bindImageInfo.image = image;
    bindImageInfo.memory = memory;
    bindImageInfo.memoryOffset = 0;

    result = SHARED_GR_VULKAN_CALL(interface, BindImageMemory2(device, 1, &bindImageInfo));
    if (result != VK_SUCCESS) {
        SKIA_LOG_E("Failed to bind image memory for AHB (result:%d)", result);
        SHARED_GR_VULKAN_CALL(interface, FreeMemory(device, memory, nullptr));
        return false;
    }

    outVulkanAlloc->fMemory = memory;
    outVulkanAlloc->fOffset = 0;
    outVulkanAlloc->fSize = hwbProps.allocationSize;
    outVulkanAlloc->fFlags = 0;
    outVulkanAlloc->fBackendMemory = 0;
    return true;
}

#endif  // SK_BUILD_FOR_ANDROID

static std::string fetch_device_lost_message(uint32_t kind, int32_t vkResult) {
    char stackBuf[128];
    size_t needed = skia_rs_vk_device_lost_message(
            kind, vkResult, reinterpret_cast<uint8_t*>(stackBuf), sizeof(stackBuf));
    if (needed <= sizeof(stackBuf)) {
        return std::string(stackBuf, needed);
    }
    std::string out(needed, '\0');
    skia_rs_vk_device_lost_message(
            kind, vkResult, reinterpret_cast<uint8_t*>(out.data()), needed);
    return out;
}

void InvokeDeviceLostCallback(const skgpu::VulkanInterface* vulkanInterface,
                              VkDevice vkDevice,
                              skgpu::VulkanDeviceLostContext deviceLostContext,
                              skgpu::VulkanDeviceLostProc deviceLostProc,
                              bool supportsDeviceFaultInfoExtension,
                              bool isUnknownError) {
    if (!deviceLostProc) {
        return;
    }

    std::vector<VkDeviceFaultAddressInfoEXT> addressInfos = {};
    std::vector<VkDeviceFaultVendorInfoEXT> vendorInfos = {};
    std::vector<std::byte> vendorBinaryData = {};

    if (isUnknownError) {
        deviceLostProc(deviceLostContext,
                       fetch_device_lost_message(0, 0),
                       addressInfos,
                       vendorInfos,
                       vendorBinaryData);
        return;
    }

    if (!supportsDeviceFaultInfoExtension) {
        deviceLostProc(deviceLostContext,
                       fetch_device_lost_message(1, 0),
                       addressInfos,
                       vendorInfos,
                       vendorBinaryData);
        return;
    }

    VkDeviceFaultCountsEXT faultCounts = {};
    faultCounts.sType = VK_STRUCTURE_TYPE_DEVICE_FAULT_COUNTS_EXT;
    VkResult result = SHARED_GR_VULKAN_CALL(
            vulkanInterface, GetDeviceFaultInfo(vkDevice, &faultCounts, nullptr));
    if (result != VK_SUCCESS) {
        deviceLostProc(deviceLostContext,
                       fetch_device_lost_message(2, static_cast<int32_t>(result)),
                       addressInfos,
                       vendorInfos,
                       vendorBinaryData);
        return;
    }

    addressInfos.resize(faultCounts.addressInfoCount);
    vendorInfos.resize(faultCounts.vendorInfoCount);
    vendorBinaryData.resize(faultCounts.vendorBinarySize);

    VkDeviceFaultInfoEXT faultInfo = {};
    faultInfo.sType = VK_STRUCTURE_TYPE_DEVICE_FAULT_INFO_EXT;
    faultInfo.pAddressInfos = addressInfos.data();
    faultInfo.pVendorInfos = vendorInfos.data();
    faultInfo.pVendorBinaryData =
            faultCounts.vendorBinarySize > 0 ? vendorBinaryData.data() : nullptr;
    result = SHARED_GR_VULKAN_CALL(
            vulkanInterface, GetDeviceFaultInfo(vkDevice, &faultCounts, &faultInfo));
    if (result != VK_SUCCESS) {
        deviceLostProc(deviceLostContext,
                       fetch_device_lost_message(3, static_cast<int32_t>(result)),
                       addressInfos,
                       vendorInfos,
                       vendorBinaryData);
        return;
    }

    deviceLostProc(deviceLostContext,
                   std::string(faultInfo.description),
                   addressInfos,
                   vendorInfos,
                   vendorBinaryData);
}

#undef SHARED_GR_VULKAN_CALL

sk_sp<skgpu::VulkanInterface> MakeInterface(const skgpu::VulkanBackendContext& context,
                                            const skgpu::VulkanExtensions* extOverride,
                                            uint32_t* instanceVersionOut,
                                            uint32_t* physDevVersionOut) {
    if (!extOverride) {
        extOverride = context.fVkExtensions;
    }
    SkASSERT(extOverride);
    PFN_vkEnumerateInstanceVersion localEnumerateInstanceVersion =
            reinterpret_cast<PFN_vkEnumerateInstanceVersion>(
                    context.fGetProc("vkEnumerateInstanceVersion", VK_NULL_HANDLE, VK_NULL_HANDLE));
    uint32_t rawInstanceVersion = 0;
    SkASSERT(localEnumerateInstanceVersion != nullptr);
    VkResult err = localEnumerateInstanceVersion(&rawInstanceVersion);
    if (err) {
        return nullptr;
    }

    PFN_vkGetPhysicalDeviceProperties localGetPhysicalDeviceProperties =
            reinterpret_cast<PFN_vkGetPhysicalDeviceProperties>(context.fGetProc(
                    "vkGetPhysicalDeviceProperties", context.fInstance, VK_NULL_HANDLE));
    SkASSERT(localGetPhysicalDeviceProperties != nullptr);

    VkPhysicalDeviceProperties physDeviceProperties;
    localGetPhysicalDeviceProperties(context.fPhysicalDevice, &physDeviceProperties);

    FfiResolvedApiVersions resolved = skia_rs_vk_resolve_make_interface_versions(
            rawInstanceVersion, physDeviceProperties.apiVersion, context.fMaxAPIVersion);
    if (!resolved.valid) {
        SK_ABORT("Vulkan 1.1 is required but not available. "
                 "Instance version: %#08X, Device version: %#08X",
                 resolved.instance_version,
                 resolved.phys_dev_version);
    }

    sk_sp<skgpu::VulkanInterface> interface(new skgpu::VulkanInterface(context.fGetProc,
                                                                       context.fInstance,
                                                                       context.fDevice,
                                                                       resolved.instance_version,
                                                                       resolved.phys_dev_version,
                                                                       extOverride));
    if (!interface->validate(resolved.instance_version, resolved.phys_dev_version, extOverride)) {
        return nullptr;
    }
    if (physDevVersionOut) {
        *physDevVersionOut = resolved.phys_dev_version;
    }
    if (instanceVersionOut) {
        *instanceVersionOut = resolved.instance_version;
    }
    return interface;
}

VulkanYcbcrConversionInfo::VulkanYcbcrConversionInfo(VkFormat format,
                                                     uint64_t externalFormat,
                                                     VkSamplerYcbcrModelConversion ycbcrModel,
                                                     VkSamplerYcbcrRange ycbcrRange,
                                                     VkChromaLocation xChromaOffset,
                                                     VkChromaLocation yChromaOffset,
                                                     VkFilter chromaFilter,
                                                     VkBool32 forceExplicitReconstruction,
                                                     VkComponentMapping components,
                                                     VkFormatFeatureFlags formatFeatures)
        : fFormat(format)
        , fExternalFormat(externalFormat)
        , fYcbcrModel(ycbcrModel)
        , fYcbcrRange(ycbcrRange)
        , fXChromaOffset(xChromaOffset)
        , fYChromaOffset(yChromaOffset)
        , fChromaFilter(chromaFilter)
        , fForceExplicitReconstruction(forceExplicitReconstruction)
        , fComponents(components) {
    FfiResolvedYcbcrFlags resolved = skia_rs_vk_resolve_ycbcr_conversion_flags(
            static_cast<uint32_t>(fFormat),
            static_cast<uint32_t>(fXChromaOffset),
            static_cast<uint32_t>(fYChromaOffset),
            static_cast<uint32_t>(fChromaFilter),
            static_cast<uint32_t>(fForceExplicitReconstruction),
            static_cast<uint32_t>(formatFeatures));
#ifdef SK_DEBUG
    SkASSERT(resolved.debug_features_valid);
#endif
    fSamplerFilterMustMatchChromaFilter = resolved.sampler_filter_must_match_chroma_filter;
    fSupportsLinearFilter = resolved.supports_linear_filter;
    fChromaFilter = static_cast<VkFilter>(resolved.chroma_filter);
}

void VulkanYcbcrConversionInfo::toVkSamplerYcbcrConversionCreateInfo(
        VkSamplerYcbcrConversionCreateInfo* outInfo,
        std::optional<VkFilter>* requiredSamplerFilter) const {
    outInfo->sType = VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_CREATE_INFO;
    outInfo->pNext = nullptr;
    outInfo->format = fFormat;
    outInfo->ycbcrModel = fYcbcrModel;
    outInfo->ycbcrRange = fYcbcrRange;
    outInfo->components = fComponents;
    outInfo->xChromaOffset = fXChromaOffset;
    outInfo->yChromaOffset = fYChromaOffset;
    outInfo->chromaFilter = fChromaFilter;
    outInfo->forceExplicitReconstruction = fForceExplicitReconstruction;

    uint32_t reqFilter = 0;
    if (skia_rs_vk_ycbcr_required_sampler_filter(static_cast<uint32_t>(fChromaFilter),
                                                 fSamplerFilterMustMatchChromaFilter,
                                                 fSupportsLinearFilter,
                                                 &reqFilter)) {
        *requiredSamplerFilter = static_cast<VkFilter>(reqFilter);
    }
}

}  // namespace skgpu
