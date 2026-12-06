/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-gpu-vk-shared::preferred_features`.
// Rust directly walks & mutates the `pNext` chain and Skia-owned feature structs in place.

#include "include/gpu/vk/VulkanPreferredFeatures.h"

#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <vector>

namespace {

constexpr size_t aligned_vk_feature_size(size_t boolCount) {
    constexpr size_t kAlign = alignof(VkBaseOutStructure);
    const size_t raw = sizeof(VkBaseOutStructure) + boolCount * sizeof(VkBool32);
    return (raw + kAlign - 1) & ~(kAlign - 1);
}

static_assert(offsetof(VkPhysicalDeviceVulkan11Features, storageBuffer16BitAccess) ==
              sizeof(VkBaseOutStructure));
static_assert(offsetof(VkPhysicalDeviceVulkan12Features, samplerMirrorClampToEdge) ==
              sizeof(VkBaseOutStructure));
static_assert(offsetof(VkPhysicalDeviceVulkan13Features, robustImageAccess) ==
              sizeof(VkBaseOutStructure));
static_assert(offsetof(VkPhysicalDeviceVulkan14Features, globalPriorityQuery) ==
              sizeof(VkBaseOutStructure));
static_assert(sizeof(VkPhysicalDeviceVulkan11Features) == aligned_vk_feature_size(12));
static_assert(sizeof(VkPhysicalDeviceVulkan12Features) == aligned_vk_feature_size(47));
static_assert(sizeof(VkPhysicalDeviceVulkan13Features) == aligned_vk_feature_size(15));
static_assert(sizeof(VkPhysicalDeviceVulkan14Features) == aligned_vk_feature_size(21));
static_assert(sizeof(VkPhysicalDeviceRasterizationOrderAttachmentAccessFeaturesEXT) ==
              aligned_vk_feature_size(3));
static_assert(sizeof(VkPhysicalDeviceExtendedDynamicState2FeaturesEXT) ==
              aligned_vk_feature_size(3));
static_assert(sizeof(VkPhysicalDeviceSubgroupSizeControlFeatures) == aligned_vk_feature_size(2));

constexpr SkiaRsVkPreferredFeaturesBuildConfig current_build_config() {
    SkiaRsVkPreferredFeaturesBuildConfig cfg{};
#if defined(SK_BUILD_FOR_ANDROID)
    cfg.is_android = true;
#endif
#if defined(SK_DISABLE_GRAPHICS_PIPELINE_LIBRARY)
    cfg.disable_graphics_pipeline_library = true;
#endif
#if defined(SK_DISABLE_HOST_IMAGE_COPY)
    cfg.disable_host_image_copy = true;
#endif
    return cfg;
}

}  // namespace

namespace skgpu {

VulkanPreferredFeatures::~VulkanPreferredFeatures() {
    const SkiaRsVkDestructorWarnings w = skia_rs_vk_preferred_features_check_destructor(
            fHasAddedToInstanceExtensions, fHasAddedFeaturesToQuery, fHasAddedFeaturesToEnable);
    if (w.warn_no_query) {
        SkDebugf("WARNING: VulkanPreferredFeatures::addFeaturesToQuery() was not called\n");
    }
    if (w.warn_no_enable) {
        SkDebugf("WARNING: VulkanPreferredFeatures::addFeaturesToEnable() was not called\n");
    }
}

void VulkanPreferredFeatures::init(uint32_t appAPIVersion) {
    fAPIVersion = appAPIVersion;
    SkASSERT(skia_rs_vk_preferred_features_is_valid_api_version(fAPIVersion));
}

void VulkanPreferredFeatures::addToInstanceExtensions(
        const VkExtensionProperties* /*instanceExtensions*/,
        size_t /*instanceExtensionCount*/,
        std::vector<const char*>& /*appExtensions*/) {
    fHasAddedToInstanceExtensions = true;
}

void VulkanPreferredFeatures::addFeaturesToQuery(const VkExtensionProperties* deviceExtensions,
                                                 size_t deviceExtensionCount,
                                                 VkPhysicalDeviceFeatures2& appFeatures) {
    std::array<void*, 22> members = {
            &fVulkan11,
            &fVulkan12,
            &fVulkan13,
            &fVulkan14,
            &fRasterizationOrderAttachmentAccess,
            &fBlendOperationAdvanced,
            &fExtendedDynamicState,
            &fExtendedDynamicState2,
            &fVertexInputDynamicState,
            &fGraphicsPipelineLibrary,
            &fSamplerYcbcrConversion,
            &fRGBA10x6Formats,
            &fSynchronization2,
            &fDynamicRendering,
            &fDynamicRenderingLocalRead,
            &fMultisampledRenderToSingleSampled,
            &fHostImageCopy,
            &fPipelineCreationCacheControl,
            &fPipelineProtectedAccess,
            &fSubgroupSizeControl,
            &fShaderMaximalReconvergence,
            &fFrameBoundary,
    };
    const SkiaRsVkPreferredFeaturesBuildConfig cfg = current_build_config();
    const char* extCstrs[11] = {};
    skia_rs_vk_preferred_features_apply_query(
            fAPIVersion, deviceExtensions, deviceExtensionCount, &appFeatures, members.data(),
            &cfg, extCstrs);

    if (extCstrs[0]) fRasterizationOrderAttachmentAccessExtension = extCstrs[0];
    if (extCstrs[1]) fDriverPropertiesExtension = extCstrs[1];
    if (extCstrs[2]) fCreateRenderpass2Extension = extCstrs[2];
    if (extCstrs[3]) fLoadStoreOpNoneExtension = extCstrs[3];
    if (extCstrs[4]) fConservativeRasterizationExtension = extCstrs[4];
#if defined(SK_BUILD_FOR_ANDROID)
    if (extCstrs[5]) fExternalMemoryAHardwareBufferExtension = extCstrs[5];
#endif
    if (extCstrs[6]) fPipelineLibraryExtension = extCstrs[6];
    if (extCstrs[7]) fCopyCommands2Extension = extCstrs[7];
    if (extCstrs[8]) fFormatFeatureFlags2Extension = extCstrs[8];
    if (extCstrs[9]) fDepthStencilResolveExtension = extCstrs[9];
#if defined(SK_BUILD_FOR_ANDROID)
    if (extCstrs[10]) fQueueFamilyForeignExtension = extCstrs[10];
#endif
    fHasAddedFeaturesToQuery = true;
}

void VulkanPreferredFeatures::addFeaturesToEnable(std::vector<const char*>& appExtensions,
                                                  VkPhysicalDeviceFeatures2& appFeatures) {
    if (!fHasAddedFeaturesToQuery) {
        SkDebugf("WARNING: VulkanPreferredFeatures::addFeaturesToQuery() was not called before "
                 "addFeaturesToEnable, performance may degrade\n");
    }
    SkASSERT(fHasAddedFeaturesToQuery);

    std::array<void*, 22> members = {
            &fVulkan11,
            &fVulkan12,
            &fVulkan13,
            &fVulkan14,
            &fRasterizationOrderAttachmentAccess,
            &fBlendOperationAdvanced,
            &fExtendedDynamicState,
            &fExtendedDynamicState2,
            &fVertexInputDynamicState,
            &fGraphicsPipelineLibrary,
            &fSamplerYcbcrConversion,
            &fRGBA10x6Formats,
            &fSynchronization2,
            &fDynamicRendering,
            &fDynamicRenderingLocalRead,
            &fMultisampledRenderToSingleSampled,
            &fHostImageCopy,
            &fPipelineCreationCacheControl,
            &fPipelineProtectedAccess,
            &fSubgroupSizeControl,
            &fShaderMaximalReconvergence,
            &fFrameBoundary,
    };

    SkiaRsVkSavedExtSelections saved{};
    saved.rasterization_order_ext = fRasterizationOrderAttachmentAccessExtension;
    saved.driver_properties_ext = fDriverPropertiesExtension != nullptr;
    saved.create_renderpass2_ext = fCreateRenderpass2Extension != nullptr;
    saved.load_store_op_none_ext = fLoadStoreOpNoneExtension;
    saved.conservative_rasterization_ext = fConservativeRasterizationExtension != nullptr;
#if defined(SK_BUILD_FOR_ANDROID)
    saved.external_memory_ahardware_buffer_ext = fExternalMemoryAHardwareBufferExtension != nullptr;
    saved.queue_family_foreign_ext = fQueueFamilyForeignExtension != nullptr;
    constexpr bool kIsAndroid = true;
#else
    constexpr bool kIsAndroid = false;
#endif
    saved.pipeline_library_ext = fPipelineLibraryExtension != nullptr;
    saved.copy_commands2_ext = fCopyCommands2Extension != nullptr;
    saved.format_feature_flags2_ext = fFormatFeatureFlags2Extension != nullptr;
    saved.depth_stencil_resolve_ext = fDepthStencilResolveExtension != nullptr;

    constexpr size_t kMaxNewExts = 32;
    const char* newExts[kMaxNewExts] = {};
    size_t newExtCount = 0;
    skia_rs_vk_preferred_features_apply_enable(
            fAPIVersion, &saved, appExtensions.data(), appExtensions.size(), &appFeatures,
            members.data(), kIsAndroid, newExts, kMaxNewExts, &newExtCount);
    SkASSERT(newExtCount <= kMaxNewExts);
    appExtensions.insert(appExtensions.end(), newExts, newExts + newExtCount);
    fHasAddedFeaturesToEnable = true;
}

}  // namespace skgpu
