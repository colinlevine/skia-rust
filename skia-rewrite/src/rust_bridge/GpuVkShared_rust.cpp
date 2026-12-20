/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-gpu-vk-shared`:
//   VulkanExtensions, VulkanInterface, VulkanMemory, VulkanMutableTextureState, VulkanUtilsPriv.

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
#include "src/gpu/MutableTextureStatePriv.h"
#include "src/gpu/vk/VulkanInterface.h"
#include "src/gpu/vk/VulkanMemory.h"
#include "src/gpu/vk/VulkanMutableTextureStatePriv.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"

#include <cinttypes>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <optional>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace skgpu {

namespace {

// Compile-time verification that `VulkanInterface::Functions` is a flat array of
// function pointers matching Rust `slot_to_functions_index()`.
#ifdef SK_BUILD_FOR_ANDROID
constexpr size_t kVkFnCount = 174;
#else
constexpr size_t kVkFnCount = 172;
#endif
static_assert(std::is_standard_layout_v<VulkanInterface::Functions>);
static_assert(std::is_trivially_copyable_v<VulkanInterface::Functions>);
static_assert(sizeof(VulkanInterface::Functions) == kVkFnCount * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fCreateInstance) == 0 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fDestroyInstance) == 1 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fGetPhysicalDeviceProperties) ==
              6 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fQueueSubmit) == 16 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fCreateFence) == 33 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fCmdPipelineBarrier) ==
              124 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fCreateRenderPass2) ==
              147 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fCreateSamplerYcbcrConversion) ==
              167 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fGetDeviceFaultInfo) ==
              169 * sizeof(const void*));
static_assert(offsetof(VulkanInterface::Functions, fCopyMemoryToImage) ==
              171 * sizeof(const void*));

const void* invoke_get_proc_cb(void* ctx, const char* name, void* inst, void* dev) {
    const auto* getProc = static_cast<const VulkanGetProc*>(ctx);
    return reinterpret_cast<const void*>(
            (*getProc)(name, static_cast<VkInstance>(inst), static_cast<VkDevice>(dev)));
}

SkiaRsVkInterfaceExtFlags collect_interface_ext_flags(const VulkanExtensions* ext) {
    SkiaRsVkInterfaceExtFlags f{};
    if (!ext) {
        return f;
    }
    f.has_create_renderpass2 = ext->hasExtension(VK_KHR_CREATE_RENDERPASS_2_EXTENSION_NAME, 1);
    f.has_extended_dynamic_state =
            ext->hasExtension(VK_EXT_EXTENDED_DYNAMIC_STATE_EXTENSION_NAME, 1);
    f.has_extended_dynamic_state2 =
            ext->hasExtension(VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXTENSION_NAME, 1);
    f.has_vertex_input_dynamic_state =
            ext->hasExtension(VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXTENSION_NAME, 1);
    f.has_device_fault = ext->hasExtension(VK_EXT_DEVICE_FAULT_EXTENSION_NAME, 1);
    f.has_host_image_copy = ext->hasExtension(VK_EXT_HOST_IMAGE_COPY_EXTENSION_NAME, 1);
#ifdef SK_BUILD_FOR_ANDROID
    f.has_android_ahb_v2 = ext->hasExtension(
            VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME, 2);
#endif
    return f;
}

void emit_vk_ext_entry(void* ctx, const char* name, size_t len, uint32_t specVersion) {
    auto* arr = static_cast<skia_private::TArray<VulkanExtensions::Info>*>(ctx);
    VulkanExtensions::Info& info = arr->push_back();
    info.fName.set(name, len);
    info.fSpecVersion = specVersion;
}

}  // namespace

// ============================================================================
// 1. VulkanExtensions
// ============================================================================

void VulkanExtensions::init(VulkanGetProc getProc,
                            VkInstance instance,
                            VkPhysicalDevice physDev,
                            uint32_t instanceExtensionCount,
                            const char* const* instanceExtensions,
                            uint32_t deviceExtensionCount,
                            const char* const* deviceExtensions) {
    std::vector<const char*> existingNames(fExtensions.size());
    std::vector<uint32_t> existingVersions(fExtensions.size());
    for (int i = 0; i < fExtensions.size(); ++i) {
        existingNames[i] = fExtensions[i].fName.c_str();
        existingVersions[i] = fExtensions[i].fSpecVersion;
    }
    skia_private::TArray<Info> merged;
    skia_rs_vk_extensions_merge(existingNames.data(), existingVersions.data(), existingNames.size(),
                                instanceExtensions, instanceExtensionCount,
                                deviceExtensions, deviceExtensionCount,
                                &emit_vk_ext_entry, &merged);
    fExtensions = std::move(merged);
    this->getSpecVersions(std::move(getProc), instance, physDev);
}

void VulkanExtensions::getSpecVersions(const VulkanGetProc& getProc,
                                       VkInstance instance,
                                       VkPhysicalDevice physDevice) {
    if (instance == VK_NULL_HANDLE) {
        return;
    }
    std::vector<const char*> sortedNames(fExtensions.size());
    std::vector<uint32_t> versions(fExtensions.size());
    for (int i = 0; i < fExtensions.size(); ++i) {
        sortedNames[i] = fExtensions[i].fName.c_str();
        versions[i] = fExtensions[i].fSpecVersion;
    }
    skia_rs_vk_extensions_query_spec_versions(
            &invoke_get_proc_cb, const_cast<VulkanGetProc*>(&getProc), instance, physDevice,
            sortedNames.data(), versions.data(), sortedNames.size());
    for (int i = 0; i < fExtensions.size(); ++i) {
        fExtensions[i].fSpecVersion = versions[i];
    }
}

bool VulkanExtensions::hasExtension(const char ext[], uint32_t minVersion) const {
    if (fExtensions.empty()) {
        return false;
    }
    std::vector<const char*> names(fExtensions.size());
    std::vector<uint32_t> versions(fExtensions.size());
    for (int i = 0; i < fExtensions.size(); ++i) {
        names[i] = fExtensions[i].fName.c_str();
        versions[i] = fExtensions[i].fSpecVersion;
    }
    return skia_rs_vk_extensions_has_extension(
            names.data(), versions.data(), names.size(), ext, minVersion);
}

// ============================================================================
// 2. VulkanInterface
// ============================================================================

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
    const SkiaRsVkInterfaceExtFlags extFlags = collect_interface_ext_flags(extensions);
#ifdef SK_BUILD_FOR_ANDROID
    constexpr bool kIsAndroid = true;
#else
    constexpr bool kIsAndroid = false;
#endif
    const void* ptrs[kVkFnCount] = {};
    skia_rs_vk_interface_init(&invoke_get_proc_cb, &getProc, instance, device,
                              instanceVersion, physicalDeviceVersion, &extFlags, kIsAndroid,
                              ptrs, kVkFnCount);
    std::memcpy(&fFunctions, ptrs, sizeof(fFunctions));
}

bool VulkanInterface::validate(uint32_t instanceVersion,
                               uint32_t physicalDeviceVersion,
                               const VulkanExtensions* extensions) const {
    const SkiaRsVkInterfaceExtFlags extFlags = collect_interface_ext_flags(extensions);
#ifdef SK_BUILD_FOR_ANDROID
    constexpr bool kIsAndroid = true;
#else
    constexpr bool kIsAndroid = false;
#endif
    const void* ptrs[kVkFnCount];
    std::memcpy(ptrs, &fFunctions, sizeof(fFunctions));
    int32_t missingSlot = -1;
    const bool ok = skia_rs_vk_interface_validate_fns(
            instanceVersion, physicalDeviceVersion, &extFlags, kIsAndroid,
            ptrs, kVkFnCount, &missingSlot);
#ifdef SK_DEBUG
    if (!ok) {
        SkDebugf("%s:%d VulkanInterface::validate() failed (slot %d).\n",
                 __FILE__, __LINE__, missingSlot);
    }
#endif
    return ok;
}

// ============================================================================
// 3. VulkanMemory
// ============================================================================

namespace VulkanMemory {

using BufferUsage = VulkanMemoryAllocator::BufferUsage;

bool AllocBufferMemory(VulkanMemoryAllocator* allocator, VkBuffer buffer,
                       skgpu::Protected isProtected, BufferUsage usage,
                       bool shouldPersistentlyMapCpuToGpu,
                       const std::function<CheckResult>& checkResult, VulkanAlloc* alloc) {
    VulkanBackendMemory memory = 0;
    const uint32_t flags = skia_rs_vk_memory_alloc_buffer_flags(
            static_cast<uint32_t>(usage), isProtected == Protected::kYes,
            shouldPersistentlyMapCpuToGpu);
    if (!checkResult(allocator->allocateBufferMemory(buffer, usage, flags, &memory))) {
        return false;
    }
    allocator->getAllocInfo(memory, alloc);
    return true;
}

void FreeBufferMemory(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc) {
    SkASSERT(alloc.fBackendMemory);
    allocator->freeMemory(alloc.fBackendMemory);
}

bool AllocImageMemory(VulkanMemoryAllocator* allocator, VkImage image, Protected isProtected,
                      bool forceDedicatedMemory, bool useLazyAllocation,
                      const std::function<CheckResult>& checkResult, VulkanAlloc* alloc) {
    VulkanBackendMemory memory = 0;
    const uint32_t flags = skia_rs_vk_memory_alloc_image_flags(
            isProtected == Protected::kYes, forceDedicatedMemory, useLazyAllocation);
    if (!checkResult(allocator->allocateImageMemory(image, flags, &memory))) {
        return false;
    }
    allocator->getAllocInfo(memory, alloc);
    return true;
}

void FreeImageMemory(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc) {
    SkASSERT(alloc.fBackendMemory);
    allocator->freeMemory(alloc.fBackendMemory);
}

void* MapAlloc(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc,
               const std::function<CheckResult>& checkResult) {
    SkASSERT(skia_rs_vk_memory_is_mappable(alloc.fFlags));
    SkASSERT(alloc.fBackendMemory);
    void* mapPtr = nullptr;
    return checkResult(allocator->mapMemory(alloc.fBackendMemory, &mapPtr)) ? mapPtr : nullptr;
}

void UnmapAlloc(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc) {
    SkASSERT(alloc.fBackendMemory);
    allocator->unmapMemory(alloc.fBackendMemory);
}

void GetNonCoherentMappedMemoryRange(const VulkanAlloc& alloc, VkDeviceSize offset,
                                     VkDeviceSize size, VkDeviceSize alignment,
                                     VkMappedMemoryRange* range) {
    SkASSERT(skia_rs_vk_memory_is_noncoherent(alloc.fFlags));
    uint64_t outOffset = 0, outSize = 0;
    skia_rs_vk_memory_non_coherent_range(
            alloc.fOffset, alloc.fSize, alloc.fFlags, offset, size, alignment, &outOffset, &outSize);
    *range = {VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE, nullptr, alloc.fMemory, outOffset, outSize};
}

void FlushMappedAlloc(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc,
                      VkDeviceSize offset, VkDeviceSize size,
                      const std::function<CheckResult>& checkResult) {
    if (skia_rs_vk_memory_is_noncoherent(alloc.fFlags)) {
        SkASSERT(offset == 0 && size <= alloc.fSize && alloc.fBackendMemory);
        checkResult(allocator->flushMemory(alloc.fBackendMemory, offset, size));
    }
}

void InvalidateMappedAlloc(VulkanMemoryAllocator* allocator, const VulkanAlloc& alloc,
                           VkDeviceSize offset, VkDeviceSize size,
                           const std::function<CheckResult>& checkResult) {
    if (skia_rs_vk_memory_is_noncoherent(alloc.fFlags)) {
        SkASSERT(offset == 0 && size <= alloc.fSize && alloc.fBackendMemory);
        checkResult(allocator->invalidateMemory(alloc.fBackendMemory, offset, size));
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
            : fState(skia_rs_vk_mutable_texture_state_init(
                      static_cast<int32_t>(layout), queueFamilyIndex)) {}
#if defined(SK_DEBUG)
    BackendApi type() const override { return BackendApi::kVulkan; }
#endif
    void copyTo(AnyStateData& formatData) const override {
        formatData.emplace<VulkanMutableTextureState>(
                static_cast<VkImageLayout>(skia_rs_vk_mutable_texture_state_get_layout(&fState)),
                skia_rs_vk_mutable_texture_state_get_queue_family(&fState));
    }
    SkiaRsVkMutableTextureState fState;
};

static const VulkanMutableTextureState* cast_mts(const MutableTextureState* mts) {
    auto data = skgpu::MutableTextureStatePriv::GetStateData(mts);
    SkASSERT(!data || data->type() == BackendApi::kVulkan);
    return static_cast<const VulkanMutableTextureState*>(data);
}
static VulkanMutableTextureState* cast_mts(MutableTextureState* mts) {
    auto data = skgpu::MutableTextureStatePriv::GetStateData(mts);
    SkASSERT(!data || data->type() == BackendApi::kVulkan);
    return static_cast<VulkanMutableTextureState*>(data);
}

MutableTextureState MakeVulkan(VkImageLayout layout, uint32_t queueFamilyIndex) {
    return MutableTextureStatePriv::MakeMutableTextureState(
            BackendApi::kVulkan, VulkanMutableTextureState(layout, queueFamilyIndex));
}

VkImageLayout GetVkImageLayout(const MutableTextureState& s) { return GetVkImageLayout(&s); }
VkImageLayout GetVkImageLayout(const MutableTextureState* s) {
    SkASSERT(s && s->backend() == BackendApi::kVulkan);
    return static_cast<VkImageLayout>(
            skia_rs_vk_mutable_texture_state_get_layout(&cast_mts(s)->fState));
}
void SetVkImageLayout(MutableTextureState* s, VkImageLayout layout) {
    SkASSERT(s->backend() == BackendApi::kVulkan);
    skia_rs_vk_mutable_texture_state_set_layout(&cast_mts(s)->fState, static_cast<int32_t>(layout));
}
uint32_t GetVkQueueFamilyIndex(const MutableTextureState& s) { return GetVkQueueFamilyIndex(&s); }
uint32_t GetVkQueueFamilyIndex(const MutableTextureState* s) {
    SkASSERT(s && s->backend() == BackendApi::kVulkan);
    return skia_rs_vk_mutable_texture_state_get_queue_family(&cast_mts(s)->fState);
}
void SetVkQueueFamilyIndex(MutableTextureState* s, uint32_t idx) {
    SkASSERT(s->backend() == BackendApi::kVulkan);
    skia_rs_vk_mutable_texture_state_set_queue_family(&cast_mts(s)->fState, idx);
}

}  // namespace MutableTextureStates

// ============================================================================
// 5. VulkanUtilsPriv
// ============================================================================

DriverVersion ParseVulkanDriverVersion(VkDriverId driverId, uint32_t driverVersion) {
    SkiaRsVkDriverVersion v =
            skia_rs_vk_parse_driver_version(static_cast<uint32_t>(driverId), driverVersion);
    return DriverVersion(static_cast<int>(v.major), static_cast<int>(v.minor));
}

#ifdef SK_BUILD_FOR_ANDROID
void GetYcbcrConversionInfoFromFormatProps(
        VulkanYcbcrConversionInfo* outInfo,
        const VkAndroidHardwareBufferFormatPropertiesANDROID& props) {
    *outInfo = VulkanYcbcrConversionInfo(
            props.externalFormat, props.suggestedYcbcrModel, props.suggestedYcbcrRange,
            props.suggestedXChromaOffset, props.suggestedYChromaOffset,
            static_cast<VkFilter>(skia_rs_vk_ahb_ycbcr_chroma_filter(props.formatFeatures)),
            VK_FALSE, props.samplerYcbcrConversionComponents, props.formatFeatures);
}

bool GetAHardwareBufferProperties(
        VkAndroidHardwareBufferFormatPropertiesANDROID* outHwbFormatProps,
        VkAndroidHardwareBufferPropertiesANDROID* outHwbProps,
        const skgpu::VulkanInterface* iface, const AHardwareBuffer* hwBuffer, VkDevice device) {
    outHwbFormatProps->sType = VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_FORMAT_PROPERTIES_ANDROID;
    outHwbFormatProps->pNext = nullptr;
    outHwbProps->sType = VK_STRUCTURE_TYPE_ANDROID_HARDWARE_BUFFER_PROPERTIES_ANDROID;
    outHwbProps->pNext = outHwbFormatProps;
    VkResult r = iface->fFunctions.fGetAndroidHardwareBufferProperties(device, hwBuffer, outHwbProps);
    if (r != VK_SUCCESS) {
        SKIA_LOG_E("Failed to get AndroidHardwareBufferProperties (result:%d)", r);
#if __ANDROID_API__ >= 26
        AHardwareBuffer_Desc d;
        AHardwareBuffer_describe(hwBuffer, &d);
        SKIA_LOG_E("^ %" PRIu32 "x%" PRIu32 " AHB -- format:%" PRIu32 ", usage:%" PRIu64
                   ", layers:%" PRIu32, d.width, d.height, d.format, d.usage, d.layers);
#endif
        return false;
    }
    return true;
}

bool AllocateAndBindImageMemory(skgpu::VulkanAlloc* outAlloc, VkImage image,
                                const VkPhysicalDeviceMemoryProperties2& phyDevMemProps,
                                const VkAndroidHardwareBufferPropertiesANDROID& hwbProps,
                                AHardwareBuffer* hardwareBuffer,
                                const skgpu::VulkanInterface* iface, VkDevice device) {
    const auto& pdmp = phyDevMemProps.memoryProperties;
    uint32_t propFlags[VK_MAX_MEMORY_TYPES];
    for (uint32_t i = 0; i < pdmp.memoryTypeCount; ++i) {
        propFlags[i] = pdmp.memoryTypes[i].propertyFlags;
    }
    uint32_t typeIndex = 0;
    if (!skia_rs_vk_ahb_select_memory_type(
                hwbProps.memoryTypeBits, propFlags, pdmp.memoryTypeCount, &typeIndex)) {
        SKIA_LOG_E("Failed to find compatible memory type for AHB. memoryTypeBits: 0x%x",
                   hwbProps.memoryTypeBits);
        return false;
    }
    VkImportAndroidHardwareBufferInfoANDROID importInfo{
            VK_STRUCTURE_TYPE_IMPORT_ANDROID_HARDWARE_BUFFER_INFO_ANDROID, nullptr, hardwareBuffer};
    VkMemoryDedicatedAllocateInfo dedInfo{
            VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO, &importInfo, image, VK_NULL_HANDLE};
    VkMemoryAllocateInfo allocInfo{
            VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, &dedInfo, hwbProps.allocationSize, typeIndex};
    VkDeviceMemory memory;
    VkResult r = iface->fFunctions.fAllocateMemory(device, &allocInfo, nullptr, &memory);
    if (r != VK_SUCCESS) {
        SKIA_LOG_E("Failed to allocate device memory for AHB (result:%d)", r);
        return false;
    }
    VkBindImageMemoryInfo bindInfo{
            VK_STRUCTURE_TYPE_BIND_IMAGE_MEMORY_INFO, nullptr, image, memory, 0};
    r = iface->fFunctions.fBindImageMemory2(device, 1, &bindInfo);
    if (r != VK_SUCCESS) {
        SKIA_LOG_E("Failed to bind image memory for AHB (result:%d)", r);
        iface->fFunctions.fFreeMemory(device, memory, nullptr);
        return false;
    }
    outAlloc->fMemory = memory;
    outAlloc->fOffset = 0;
    outAlloc->fSize = hwbProps.allocationSize;
    outAlloc->fFlags = 0;
    outAlloc->fBackendMemory = 0;
    return true;
}
#endif  // SK_BUILD_FOR_ANDROID

static std::string fetch_device_lost_message(uint32_t kind, int32_t vkResult) {
    char buf[128];
    size_t needed = skia_rs_vk_device_lost_message(
            kind, vkResult, reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    if (needed <= sizeof(buf)) {
        return std::string(buf, needed);
    }
    std::string out(needed, '\0');
    skia_rs_vk_device_lost_message(kind, vkResult, reinterpret_cast<uint8_t*>(out.data()), needed);
    return out;
}

void InvokeDeviceLostCallback(const skgpu::VulkanInterface* iface, VkDevice vkDevice,
                              skgpu::VulkanDeviceLostContext ctx,
                              skgpu::VulkanDeviceLostProc proc,
                              bool supportsFaultInfo, bool isUnknownError) {
    if (!proc) {
        return;
    }
    std::vector<VkDeviceFaultAddressInfoEXT> addrInfos;
    std::vector<VkDeviceFaultVendorInfoEXT> vendorInfos;
    std::vector<std::byte> vendorBinary;
    if (isUnknownError || !supportsFaultInfo) {
        proc(ctx, fetch_device_lost_message(isUnknownError ? 0 : 1, 0),
             addrInfos, vendorInfos, vendorBinary);
        return;
    }
    VkDeviceFaultCountsEXT counts{};
    counts.sType = VK_STRUCTURE_TYPE_DEVICE_FAULT_COUNTS_EXT;
    VkResult r = iface->fFunctions.fGetDeviceFaultInfo(vkDevice, &counts, nullptr);
    if (r != VK_SUCCESS) {
        proc(ctx, fetch_device_lost_message(2, static_cast<int32_t>(r)),
             addrInfos, vendorInfos, vendorBinary);
        return;
    }
    addrInfos.resize(counts.addressInfoCount);
    vendorInfos.resize(counts.vendorInfoCount);
    vendorBinary.resize(counts.vendorBinarySize);
    VkDeviceFaultInfoEXT info{};
    info.sType = VK_STRUCTURE_TYPE_DEVICE_FAULT_INFO_EXT;
    info.pAddressInfos = addrInfos.data();
    info.pVendorInfos = vendorInfos.data();
    info.pVendorBinaryData = counts.vendorBinarySize > 0 ? vendorBinary.data() : nullptr;
    r = iface->fFunctions.fGetDeviceFaultInfo(vkDevice, &counts, &info);
    if (r != VK_SUCCESS) {
        proc(ctx, fetch_device_lost_message(3, static_cast<int32_t>(r)),
             addrInfos, vendorInfos, vendorBinary);
        return;
    }
    proc(ctx, std::string(info.description), addrInfos, vendorInfos, vendorBinary);
}

sk_sp<skgpu::VulkanInterface> MakeInterface(const skgpu::VulkanBackendContext& ctx,
                                            const skgpu::VulkanExtensions* extOverride,
                                            uint32_t* instanceVersionOut,
                                            uint32_t* physDevVersionOut) {
    if (!extOverride) {
        extOverride = ctx.fVkExtensions;
    }
    SkASSERT(extOverride);
    auto enumVer = reinterpret_cast<PFN_vkEnumerateInstanceVersion>(
            ctx.fGetProc("vkEnumerateInstanceVersion", VK_NULL_HANDLE, VK_NULL_HANDLE));
    SkASSERT(enumVer);
    uint32_t rawInstVer = 0;
    if (enumVer(&rawInstVer)) {
        return nullptr;
    }
    auto getProps = reinterpret_cast<PFN_vkGetPhysicalDeviceProperties>(
            ctx.fGetProc("vkGetPhysicalDeviceProperties", ctx.fInstance, VK_NULL_HANDLE));
    SkASSERT(getProps);
    VkPhysicalDeviceProperties props;
    getProps(ctx.fPhysicalDevice, &props);

    SkiaRsVkResolvedApiVersions res = skia_rs_vk_resolve_make_interface_versions(
            rawInstVer, props.apiVersion, ctx.fMaxAPIVersion);
    if (!res.valid) {
        SK_ABORT("Vulkan 1.1 is required but not available. "
                 "Instance version: %#08X, Device version: %#08X",
                 res.instance_version, res.phys_dev_version);
    }
    sk_sp<skgpu::VulkanInterface> iface(new skgpu::VulkanInterface(
            ctx.fGetProc, ctx.fInstance, ctx.fDevice,
            res.instance_version, res.phys_dev_version, extOverride));
    if (!iface->validate(res.instance_version, res.phys_dev_version, extOverride)) {
        return nullptr;
    }
    if (physDevVersionOut) *physDevVersionOut = res.phys_dev_version;
    if (instanceVersionOut) *instanceVersionOut = res.instance_version;
    return iface;
}

VulkanYcbcrConversionInfo::VulkanYcbcrConversionInfo(VkFormat format, uint64_t externalFormat,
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
    SkiaRsVkResolvedYcbcrFlags r = skia_rs_vk_resolve_ycbcr_conversion_flags(
            static_cast<uint32_t>(fFormat), static_cast<uint32_t>(fXChromaOffset),
            static_cast<uint32_t>(fYChromaOffset), static_cast<uint32_t>(fChromaFilter),
            static_cast<uint32_t>(fForceExplicitReconstruction),
            static_cast<uint32_t>(formatFeatures));
    SkASSERT(r.debug_features_valid);
    fSamplerFilterMustMatchChromaFilter = r.sampler_filter_must_match_chroma_filter;
    fSupportsLinearFilter = r.supports_linear_filter;
    fChromaFilter = static_cast<VkFilter>(r.chroma_filter);
}

void VulkanYcbcrConversionInfo::toVkSamplerYcbcrConversionCreateInfo(
        VkSamplerYcbcrConversionCreateInfo* outInfo,
        std::optional<VkFilter>* requiredSamplerFilter) const {
    *outInfo = {VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_CREATE_INFO,
                nullptr, fFormat, fYcbcrModel, fYcbcrRange, fComponents,
                fXChromaOffset, fYChromaOffset, fChromaFilter, fForceExplicitReconstruction};
    uint32_t reqFilter = 0;
    if (skia_rs_vk_ycbcr_required_sampler_filter(
                static_cast<uint32_t>(fChromaFilter), fSamplerFilterMustMatchChromaFilter,
                fSupportsLinearFilter, &reqFilter)) {
        *requiredSamplerFilter = static_cast<VkFilter>(reqFilter);
    }
}

}  // namespace skgpu
