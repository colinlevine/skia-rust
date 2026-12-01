/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.3 (`skia-rs-gpu-vk-shared`).
//
// Replaces:
//   - src/gpu/vk/VulkanPreferredFeatures.cpp

#include "include/gpu/vk/VulkanPreferredFeatures.h"

#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <vector>

namespace {

constexpr size_t kFeatureMemberCount = 22;
constexpr size_t kExtMemberCount = 11;

struct FfiBuildConfig {
    bool is_android;
    bool disable_graphics_pipeline_library;
    bool disable_host_image_copy;
};

struct FfiDestructorWarnings {
    bool warn_no_query;
    bool warn_no_enable;
};

struct FfiQueryFeaturesPlan {
    uint32_t set_stypes[kFeatureMemberCount];
    const char* set_ext_cstrs[kExtMemberCount];
    bool chain_to_query[kFeatureMemberCount];
};

struct FfiAppFeatureNode {
    uint32_t stype;
    bool is_skia_owned_vulkan_struct;
    const uint32_t* bools_ptr;
    size_t bools_len;
};

struct FfiAppNodeAction {
    bool keep_in_chain;
    bool force_enable_field0;
};

struct FfiSkiaOwnedFeatureBools {
    uint32_t vulkan11[12];
    uint32_t vulkan12[47];
    uint32_t vulkan13[15];
    uint32_t vulkan14[21];
    uint32_t rasterization_order[3];
    uint32_t extended_dynamic_state2[3];
    uint32_t subgroup_size_control[2];
};

struct FfiSavedExtSelections {
    const char* rasterization_order_ext;
    bool driver_properties_ext;
    bool create_renderpass2_ext;
    const char* load_store_op_none_ext;
    bool conservative_rasterization_ext;
    bool external_memory_ahardware_buffer_ext;
    bool pipeline_library_ext;
    bool copy_commands2_ext;
    bool format_feature_flags2_ext;
    bool depth_stencil_resolve_ext;
    bool queue_family_foreign_ext;
};

// Verify that Vulkan feature structs lay out contiguous VkBool32 fields immediately
// following VkBaseOutStructure { VkStructureType sType; void* pNext; }.
static_assert(offsetof(VkPhysicalDeviceVulkan11Features, storageBuffer16BitAccess) ==
              sizeof(VkBaseOutStructure));
static_assert(offsetof(VkPhysicalDeviceVulkan12Features, samplerMirrorClampToEdge) ==
              sizeof(VkBaseOutStructure));
static_assert(offsetof(VkPhysicalDeviceVulkan13Features, robustImageAccess) ==
              sizeof(VkBaseOutStructure));
static_assert(offsetof(VkPhysicalDeviceVulkan14Features, globalPriorityQuery) ==
              sizeof(VkBaseOutStructure));
constexpr size_t aligned_vk_feature_size(size_t boolCount) {
    constexpr size_t kAlign = alignof(VkBaseOutStructure);
    const size_t raw = sizeof(VkBaseOutStructure) + boolCount * sizeof(VkBool32);
    return (raw + kAlign - 1) & ~(kAlign - 1);
}

static_assert(sizeof(VkPhysicalDeviceVulkan11Features) == aligned_vk_feature_size(12));
static_assert(sizeof(VkPhysicalDeviceVulkan12Features) == aligned_vk_feature_size(47));
static_assert(sizeof(VkPhysicalDeviceVulkan13Features) == aligned_vk_feature_size(15));
static_assert(sizeof(VkPhysicalDeviceVulkan14Features) == aligned_vk_feature_size(21));
static_assert(sizeof(VkPhysicalDeviceRasterizationOrderAttachmentAccessFeaturesEXT) ==
              aligned_vk_feature_size(3));
static_assert(sizeof(VkPhysicalDeviceExtendedDynamicState2FeaturesEXT) ==
              aligned_vk_feature_size(3));
static_assert(sizeof(VkPhysicalDeviceSubgroupSizeControlFeatures) ==
              aligned_vk_feature_size(2));

template <typename VulkanStruct>
void chain_node(void**& chainEnd, VulkanStruct* toAdd) {
    *chainEnd = toAdd;
    chainEnd = reinterpret_cast<void**>(&toAdd->pNext);
}

inline uint32_t* vk_struct_bools(VkBaseOutStructure* node) {
    return reinterpret_cast<uint32_t*>(node + 1);
}

inline const uint32_t* vk_struct_bools_const(const VkBaseOutStructure* node) {
    return reinterpret_cast<const uint32_t*>(node + 1);
}

constexpr FfiBuildConfig current_build_config() {
    FfiBuildConfig cfg = {};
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

extern "C" {

bool skia_rs_vk_preferred_features_is_valid_api_version(uint32_t api_version);
FfiDestructorWarnings skia_rs_vk_preferred_features_check_destructor(bool has_added_inst,
                                                                     bool has_added_query,
                                                                     bool has_added_enable);
size_t skia_rs_vk_preferred_features_stype_bool_count(uint32_t stype);
void skia_rs_vk_preferred_features_plan_query(uint32_t api_version,
                                              const char* const* avail_ext_names,
                                              size_t avail_ext_count,
                                              const uint32_t* existing_app_stypes,
                                              size_t existing_app_stype_count,
                                              const FfiBuildConfig* cfg,
                                              FfiQueryFeaturesPlan* out_plan);
void skia_rs_vk_preferred_features_plan_enable(uint32_t api_version,
                                               const uint32_t* member_stypes,
                                               const FfiSavedExtSelections* saved_exts,
                                               const char* const* existing_app_exts,
                                               size_t existing_app_ext_count,
                                               const FfiAppFeatureNode* app_nodes,
                                               size_t app_node_count,
                                               FfiSkiaOwnedFeatureBools* skia_bools_io,
                                               bool is_android,
                                               const char** out_ext_cstrs,
                                               size_t out_ext_cap,
                                               size_t* out_ext_count,
                                               FfiAppNodeAction* out_node_actions,
                                               size_t out_node_cap,
                                               bool* out_append_skia_members);

}  // extern "C"

namespace skgpu {

VulkanPreferredFeatures::~VulkanPreferredFeatures() {
    const FfiDestructorWarnings w = skia_rs_vk_preferred_features_check_destructor(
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
    // Nothing to do, currently Skia does not take advantage of any additional instance extensions.
    fHasAddedToInstanceExtensions = true;
}

void VulkanPreferredFeatures::addFeaturesToQuery(const VkExtensionProperties* deviceExtensions,
                                                 size_t deviceExtensionCount,
                                                 VkPhysicalDeviceFeatures2& appFeatures) {
    std::vector<const char*> availExtNames(deviceExtensionCount);
    for (size_t i = 0; i < deviceExtensionCount; ++i) {
        availExtNames[i] = deviceExtensions[i].extensionName;
    }

    std::vector<uint32_t> existingAppStypes;
    const VkBaseInStructure* pNext = static_cast<const VkBaseInStructure*>(appFeatures.pNext);
    while (pNext) {
        existingAppStypes.push_back(static_cast<uint32_t>(pNext->sType));
        pNext = pNext->pNext;
    }

    const FfiBuildConfig cfg = current_build_config();
    FfiQueryFeaturesPlan plan = {};
    skia_rs_vk_preferred_features_plan_query(fAPIVersion,
                                             availExtNames.data(),
                                             availExtNames.size(),
                                             existingAppStypes.data(),
                                             existingAppStypes.size(),
                                             &cfg,
                                             &plan);

    VkBaseOutStructure* members[kFeatureMemberCount] = {
            reinterpret_cast<VkBaseOutStructure*>(&fVulkan11),
            reinterpret_cast<VkBaseOutStructure*>(&fVulkan12),
            reinterpret_cast<VkBaseOutStructure*>(&fVulkan13),
            reinterpret_cast<VkBaseOutStructure*>(&fVulkan14),
            reinterpret_cast<VkBaseOutStructure*>(&fRasterizationOrderAttachmentAccess),
            reinterpret_cast<VkBaseOutStructure*>(&fBlendOperationAdvanced),
            reinterpret_cast<VkBaseOutStructure*>(&fExtendedDynamicState),
            reinterpret_cast<VkBaseOutStructure*>(&fExtendedDynamicState2),
            reinterpret_cast<VkBaseOutStructure*>(&fVertexInputDynamicState),
            reinterpret_cast<VkBaseOutStructure*>(&fGraphicsPipelineLibrary),
            reinterpret_cast<VkBaseOutStructure*>(&fSamplerYcbcrConversion),
            reinterpret_cast<VkBaseOutStructure*>(&fRGBA10x6Formats),
            reinterpret_cast<VkBaseOutStructure*>(&fSynchronization2),
            reinterpret_cast<VkBaseOutStructure*>(&fDynamicRendering),
            reinterpret_cast<VkBaseOutStructure*>(&fDynamicRenderingLocalRead),
            reinterpret_cast<VkBaseOutStructure*>(&fMultisampledRenderToSingleSampled),
            reinterpret_cast<VkBaseOutStructure*>(&fHostImageCopy),
            reinterpret_cast<VkBaseOutStructure*>(&fPipelineCreationCacheControl),
            reinterpret_cast<VkBaseOutStructure*>(&fPipelineProtectedAccess),
            reinterpret_cast<VkBaseOutStructure*>(&fSubgroupSizeControl),
            reinterpret_cast<VkBaseOutStructure*>(&fShaderMaximalReconvergence),
            reinterpret_cast<VkBaseOutStructure*>(&fFrameBoundary),
    };

    for (size_t i = 0; i < kFeatureMemberCount; ++i) {
        if (plan.set_stypes[i] != 0) {
            members[i]->sType = static_cast<VkStructureType>(plan.set_stypes[i]);
        }
    }

    if (plan.set_ext_cstrs[0]) fRasterizationOrderAttachmentAccessExtension = plan.set_ext_cstrs[0];
    if (plan.set_ext_cstrs[1]) fDriverPropertiesExtension = plan.set_ext_cstrs[1];
    if (plan.set_ext_cstrs[2]) fCreateRenderpass2Extension = plan.set_ext_cstrs[2];
    if (plan.set_ext_cstrs[3]) fLoadStoreOpNoneExtension = plan.set_ext_cstrs[3];
    if (plan.set_ext_cstrs[4]) fConservativeRasterizationExtension = plan.set_ext_cstrs[4];
#if defined(SK_BUILD_FOR_ANDROID)
    if (plan.set_ext_cstrs[5]) fExternalMemoryAHardwareBufferExtension = plan.set_ext_cstrs[5];
#endif
    if (plan.set_ext_cstrs[6]) fPipelineLibraryExtension = plan.set_ext_cstrs[6];
    if (plan.set_ext_cstrs[7]) fCopyCommands2Extension = plan.set_ext_cstrs[7];
    if (plan.set_ext_cstrs[8]) fFormatFeatureFlags2Extension = plan.set_ext_cstrs[8];
    if (plan.set_ext_cstrs[9]) fDepthStencilResolveExtension = plan.set_ext_cstrs[9];
#if defined(SK_BUILD_FOR_ANDROID)
    if (plan.set_ext_cstrs[10]) fQueueFamilyForeignExtension = plan.set_ext_cstrs[10];
#endif

    for (size_t i = 0; i < kFeatureMemberCount; ++i) {
        if (plan.chain_to_query[i]) {
            SkASSERT(members[i]->sType != 0);
            AddToPNextChain(&appFeatures, members[i]);
        }
    }

    fHasAddedFeaturesToQuery = true;
}

void VulkanPreferredFeatures::addFeaturesToEnable(std::vector<const char*>& appExtensions,
                                                  VkPhysicalDeviceFeatures2& appFeatures) {
    if (!fHasAddedFeaturesToQuery) {
        SkDebugf(
                "WARNING: VulkanPreferredFeatures::addFeaturesToQuery() was not called before "
                "addFeaturesToEnable, performance may degrade\n");
    }
    SkASSERT(fHasAddedFeaturesToQuery);

    VkBaseOutStructure* members[kFeatureMemberCount] = {
            reinterpret_cast<VkBaseOutStructure*>(&fVulkan11),
            reinterpret_cast<VkBaseOutStructure*>(&fVulkan12),
            reinterpret_cast<VkBaseOutStructure*>(&fVulkan13),
            reinterpret_cast<VkBaseOutStructure*>(&fVulkan14),
            reinterpret_cast<VkBaseOutStructure*>(&fRasterizationOrderAttachmentAccess),
            reinterpret_cast<VkBaseOutStructure*>(&fBlendOperationAdvanced),
            reinterpret_cast<VkBaseOutStructure*>(&fExtendedDynamicState),
            reinterpret_cast<VkBaseOutStructure*>(&fExtendedDynamicState2),
            reinterpret_cast<VkBaseOutStructure*>(&fVertexInputDynamicState),
            reinterpret_cast<VkBaseOutStructure*>(&fGraphicsPipelineLibrary),
            reinterpret_cast<VkBaseOutStructure*>(&fSamplerYcbcrConversion),
            reinterpret_cast<VkBaseOutStructure*>(&fRGBA10x6Formats),
            reinterpret_cast<VkBaseOutStructure*>(&fSynchronization2),
            reinterpret_cast<VkBaseOutStructure*>(&fDynamicRendering),
            reinterpret_cast<VkBaseOutStructure*>(&fDynamicRenderingLocalRead),
            reinterpret_cast<VkBaseOutStructure*>(&fMultisampledRenderToSingleSampled),
            reinterpret_cast<VkBaseOutStructure*>(&fHostImageCopy),
            reinterpret_cast<VkBaseOutStructure*>(&fPipelineCreationCacheControl),
            reinterpret_cast<VkBaseOutStructure*>(&fPipelineProtectedAccess),
            reinterpret_cast<VkBaseOutStructure*>(&fSubgroupSizeControl),
            reinterpret_cast<VkBaseOutStructure*>(&fShaderMaximalReconvergence),
            reinterpret_cast<VkBaseOutStructure*>(&fFrameBoundary),
    };

    uint32_t memberStypes[kFeatureMemberCount];
    for (size_t i = 0; i < kFeatureMemberCount; ++i) {
        memberStypes[i] = static_cast<uint32_t>(members[i]->sType);
    }

    FfiSavedExtSelections savedExts = {};
    savedExts.rasterization_order_ext = fRasterizationOrderAttachmentAccessExtension;
    savedExts.driver_properties_ext = fDriverPropertiesExtension != nullptr;
    savedExts.create_renderpass2_ext = fCreateRenderpass2Extension != nullptr;
    savedExts.load_store_op_none_ext = fLoadStoreOpNoneExtension;
    savedExts.conservative_rasterization_ext = fConservativeRasterizationExtension != nullptr;
#if defined(SK_BUILD_FOR_ANDROID)
    savedExts.external_memory_ahardware_buffer_ext =
            fExternalMemoryAHardwareBufferExtension != nullptr;
    savedExts.queue_family_foreign_ext = fQueueFamilyForeignExtension != nullptr;
    constexpr bool kIsAndroid = true;
#else
    constexpr bool kIsAndroid = false;
#endif
    savedExts.pipeline_library_ext = fPipelineLibraryExtension != nullptr;
    savedExts.copy_commands2_ext = fCopyCommands2Extension != nullptr;
    savedExts.format_feature_flags2_ext = fFormatFeatureFlags2Extension != nullptr;
    savedExts.depth_stencil_resolve_ext = fDepthStencilResolveExtension != nullptr;

    std::vector<VkBaseOutStructure*> rawNodes;
    std::vector<FfiAppFeatureNode> ffiNodes;
    VkBaseOutStructure* pNext = static_cast<VkBaseOutStructure*>(appFeatures.pNext);
    while (pNext) {
        const uint32_t stype = static_cast<uint32_t>(pNext->sType);
        const size_t boolCount = skia_rs_vk_preferred_features_stype_bool_count(stype);
        const bool isSkiaOwnedVulkanStruct = (pNext == members[0] || pNext == members[1] ||
                                              pNext == members[2] || pNext == members[3] ||
                                              pNext == members[7] || pNext == members[19]);
        rawNodes.push_back(pNext);
        ffiNodes.push_back(FfiAppFeatureNode{
                stype,
                isSkiaOwnedVulkanStruct,
                boolCount > 0 ? vk_struct_bools_const(pNext) : nullptr,
                boolCount,
        });
        pNext = pNext->pNext;
    }

    FfiSkiaOwnedFeatureBools skiaBools = {};
    std::memcpy(skiaBools.vulkan11, vk_struct_bools_const(members[0]), sizeof(skiaBools.vulkan11));
    std::memcpy(skiaBools.vulkan12, vk_struct_bools_const(members[1]), sizeof(skiaBools.vulkan12));
    std::memcpy(skiaBools.vulkan13, vk_struct_bools_const(members[2]), sizeof(skiaBools.vulkan13));
    std::memcpy(skiaBools.vulkan14, vk_struct_bools_const(members[3]), sizeof(skiaBools.vulkan14));
    std::memcpy(skiaBools.rasterization_order,
                vk_struct_bools_const(members[4]),
                sizeof(skiaBools.rasterization_order));
    std::memcpy(skiaBools.extended_dynamic_state2,
                vk_struct_bools_const(members[7]),
                sizeof(skiaBools.extended_dynamic_state2));
    std::memcpy(skiaBools.subgroup_size_control,
                vk_struct_bools_const(members[19]),
                sizeof(skiaBools.subgroup_size_control));

    constexpr size_t kMaxNewExts = 32;
    const char* newExtCstrs[kMaxNewExts] = {};
    size_t newExtCount = 0;
    std::vector<FfiAppNodeAction> nodeActions(rawNodes.size());
    bool appendSkiaMembers[kFeatureMemberCount] = {};

    skia_rs_vk_preferred_features_plan_enable(fAPIVersion,
                                              memberStypes,
                                              &savedExts,
                                              appExtensions.data(),
                                              appExtensions.size(),
                                              ffiNodes.data(),
                                              ffiNodes.size(),
                                              &skiaBools,
                                              kIsAndroid,
                                              newExtCstrs,
                                              kMaxNewExts,
                                              &newExtCount,
                                              nodeActions.data(),
                                              nodeActions.size(),
                                              appendSkiaMembers);

    // Copy updated Skia-owned feature bools back into member structs.
    std::memcpy(vk_struct_bools(members[0]), skiaBools.vulkan11, sizeof(skiaBools.vulkan11));
    std::memcpy(vk_struct_bools(members[1]), skiaBools.vulkan12, sizeof(skiaBools.vulkan12));
    std::memcpy(vk_struct_bools(members[2]), skiaBools.vulkan13, sizeof(skiaBools.vulkan13));
    std::memcpy(vk_struct_bools(members[3]), skiaBools.vulkan14, sizeof(skiaBools.vulkan14));
    std::memcpy(vk_struct_bools(members[4]),
                skiaBools.rasterization_order,
                sizeof(skiaBools.rasterization_order));
    std::memcpy(vk_struct_bools(members[7]),
                skiaBools.extended_dynamic_state2,
                sizeof(skiaBools.extended_dynamic_state2));
    std::memcpy(vk_struct_bools(members[19]),
                skiaBools.subgroup_size_control,
                sizeof(skiaBools.subgroup_size_control));

    // Append newly enabled extensions.
    SkASSERT(newExtCount <= kMaxNewExts);
    for (size_t i = 0; i < newExtCount; ++i) {
        appExtensions.push_back(newExtCstrs[i]);
    }

    // Rebuild pNext chain according to Rust plan.
    void* newChainStart = nullptr;
    void** newChainEnd = &newChainStart;
    for (size_t i = 0; i < rawNodes.size(); ++i) {
        if (nodeActions[i].keep_in_chain) {
            if (nodeActions[i].force_enable_field0) {
                vk_struct_bools(rawNodes[i])[0] = VK_TRUE;
            }
            chain_node(newChainEnd, rawNodes[i]);
        }
    }

    for (size_t i = 0; i < kFeatureMemberCount; ++i) {
        if (appendSkiaMembers[i]) {
            chain_node(newChainEnd, members[i]);
        }
    }

    *newChainEnd = nullptr;
    appFeatures.pNext = newChainStart;

    fHasAddedFeaturesToEnable = true;
}

}  // namespace skgpu
