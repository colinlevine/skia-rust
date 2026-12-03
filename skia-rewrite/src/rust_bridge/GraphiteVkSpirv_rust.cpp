/*
 * Copyright 2025 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */
// Rust-backed bridge for:
// - src/gpu/graphite/vk/VulkanSpirvTransforms.cpp
// - src/gpu/graphite/vk/precompile/VulkanPrecompileShader.cpp
// - src/gpu/graphite/vk/VulkanDescriptorPool.cpp
// - src/gpu/graphite/vk/VulkanDescriptorSet.cpp

#include "include/private/SkAssert.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanDescriptorPool.h"
#include "src/gpu/graphite/vk/VulkanDescriptorSet.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanSpirvTransforms.h"

#if defined(SK_DEBUG) && defined(GPU_TEST_UTILS)
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/codegen/SkSLSPIRVValidator.h"
#endif

#if defined(SK_ENABLE_PRECOMPILE)
#include "include/gpu/graphite/vk/precompile/VulkanPrecompileShader.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "src/gpu/graphite/precompile/PrecompileImageShader.h"
#include "src/gpu/graphite/vk/VulkanYcbcrConversion.h"
#endif

#include <cstddef>
#include <cstdint>

namespace {

struct FfiDescriptorDataInput {
    uint8_t desc_type;
    uint8_t stage_flags;
    int32_t binding_index;
    uint32_t count;
};

struct FfiDescriptorPoolSize {
    uint32_t vk_type;
    uint32_t descriptor_count;
};

struct FfiVulkanYcbcrPrecompilePlan {
    bool valid;
    bool raw;
    bool wrap_in_local_matrix;
};

extern "C" {
bool skia_rs_graphite_vk_exec_transform_spirv(const uint32_t* words_in,
                                              size_t len_in,
                                              bool multisample_input_load,
                                              uint32_t** out_ptr,
                                              size_t* out_len);
void skia_rs_graphite_vk_exec_free_u32_slice(uint32_t* ptr, size_t len);

bool skia_rs_graphite_vk_exec_consolidate_pool_sizes(const FfiDescriptorDataInput* descs,
                                                     size_t desc_count,
                                                     uint32_t num_sets,
                                                     FfiDescriptorPoolSize* out_sizes,
                                                     size_t out_cap,
                                                     size_t* out_len);
bool skia_rs_graphite_vk_exec_should_leak_pool_on_error(bool must_leak_on_error,
                                                        int32_t vk_result);

bool skia_rs_graphite_vk_exec_plan_ycbcr_precompile_shader(bool ycbcr_info_is_valid,
                                                           FfiVulkanYcbcrPrecompilePlan* out);
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// VulkanSpirvTransforms
// ============================================================================

SkSL::NativeShader TransformSPIRV(const SkSL::NativeShader& spirv,
                                  const SPIRVTransformOptions& options) {
    SkSL::NativeShader result;

    uint32_t* outPtr = nullptr;
    size_t outLen = 0;
    if (skia_rs_graphite_vk_exec_transform_spirv(spirv.fBinary.data(),
                                                 spirv.fBinary.size(),
                                                 options.fMultisampleInputLoad,
                                                 &outPtr,
                                                 &outLen)) {
        if (outPtr && outLen > 0) {
            result.fBinary.assign(outPtr, outPtr + outLen);
        }
        skia_rs_graphite_vk_exec_free_u32_slice(outPtr, outLen);
    }

#if defined(SK_DEBUG) && defined(GPU_TEST_UTILS)
    static SkSL::Compiler compiler;
    if (!SkSL::ValidateSPIRV(compiler.errorReporter(), {result.fBinary})) {
        SKIA_LOG_E("SPIR-V transformations yielded invalid SPIR-V.");
    }
#endif

    return result;
}

// ============================================================================
// VulkanPrecompileShader
// ============================================================================

#if defined(SK_ENABLE_PRECOMPILE)
sk_sp<PrecompileShader> PrecompileShaders::VulkanYCbCrImage(
        const skgpu::VulkanYcbcrConversionInfo& YCbCrConversionInfo,
        ImageShaderFlags shaderFlags,
        SkSpan<const SkColorInfo> colorInfos,
        SkSpan<const SkTileMode> tileModes) {
    FfiVulkanYcbcrPrecompilePlan plan = {};
    if (!skia_rs_graphite_vk_exec_plan_ycbcr_precompile_shader(YCbCrConversionInfo.isValid(),
                                                               &plan) ||
        !plan.valid) {
        return nullptr;
    }

    sk_sp<PrecompileImageShader> shader = sk_make_sp<PrecompileImageShader>(shaderFlags,
                                                                            colorInfos,
                                                                            tileModes,
                                                                            plan.raw);
    shader->setImmutableSamplerInfo(
            VulkanYcbcrConversion::ToImmutableSamplerInfo(YCbCrConversionInfo));
    if (plan.wrap_in_local_matrix) {
        return PrecompileShaders::LocalMatrix({{ std::move(shader) }});
    }
    return shader;
}
#endif

// ============================================================================
// VulkanDescriptorPool
// ============================================================================

sk_sp<VulkanDescriptorPool> VulkanDescriptorPool::Make(
        const VulkanSharedContext* context,
        SkSpan<const DescriptorData> requestedDescCounts,
        VkDescriptorSetLayout layout,
        uint32_t numSets) {
    if (requestedDescCounts.empty() || numSets == 0) {
        return nullptr;
    }

    skia_private::STArray<kDescriptorTypeCount, FfiDescriptorDataInput> ffiDescs;
    ffiDescs.reserve_exact(requestedDescCounts.size());
    for (const DescriptorData& desc : requestedDescCounts) {
        SkASSERT(desc.fCount > 0 && desc.fCount <= kMaxNumDescriptors);
        ffiDescs.push_back({static_cast<uint8_t>(desc.fType),
                            static_cast<uint8_t>(desc.fPipelineStageFlags.value()),
                            desc.fBindingIndex,
                            desc.fCount});
    }

    FfiDescriptorPoolSize ffiPoolSizes[kDescriptorTypeCount];
    size_t consolidatedCount = 0;
    if (!skia_rs_graphite_vk_exec_consolidate_pool_sizes(ffiDescs.data(),
                                                         ffiDescs.size(),
                                                         numSets,
                                                         ffiPoolSizes,
                                                         kDescriptorTypeCount,
                                                         &consolidatedCount)) {
        SkDebugf("Failed to consolidate descriptor pool sizes (count exceeds max %d).\n",
                 kMaxNumDescriptors);
        return nullptr;
    }

    skia_private::STArray<kDescriptorTypeCount, VkDescriptorPoolSize> poolSizes;
    for (size_t i = 0; i < consolidatedCount; ++i) {
        VkDescriptorPoolSize& ps = poolSizes.push_back();
        ps.type = static_cast<VkDescriptorType>(ffiPoolSizes[i].vk_type);
        ps.descriptorCount = ffiPoolSizes[i].descriptor_count;
    }

    VkDescriptorPoolCreateInfo createInfo = {};
    createInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    createInfo.maxSets = numSets;
    createInfo.poolSizeCount = SkTo<uint32_t>(poolSizes.size());
    createInfo.pPoolSizes = poolSizes.data();

    VkDescriptorPool pool;
    VkResult result;
    VULKAN_CALL_RESULT(context,
                       result,
                       CreateDescriptorPool(context->device(),
                                            &createInfo,
                                            /*const VkAllocationCallbacks*=*/nullptr,
                                            &pool));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    return sk_sp<VulkanDescriptorPool>(new VulkanDescriptorPool(context, pool, layout));
}

VulkanDescriptorPool::VulkanDescriptorPool(const VulkanSharedContext* context,
                                           VkDescriptorPool pool,
                                           VkDescriptorSetLayout layout)
        : fSharedContext(context)
        , fDescPool(pool)
        , fDescSetLayout(layout) {}

VulkanDescriptorPool::~VulkanDescriptorPool() {
    if (fDescPool != VK_NULL_HANDLE) {
        VULKAN_CALL(fSharedContext->interface(),
                    DestroyDescriptorPool(fSharedContext->device(), fDescPool, nullptr));
    }
    if (fDescSetLayout != VK_NULL_HANDLE) {
        VULKAN_CALL(fSharedContext->interface(),
                    DestroyDescriptorSetLayout(fSharedContext->device(), fDescSetLayout, nullptr));
        fDescSetLayout = VK_NULL_HANDLE;
    }
}

// ============================================================================
// VulkanDescriptorSet
// ============================================================================

sk_sp<VulkanDescriptorSet> VulkanDescriptorSet::Make(const VulkanSharedContext* ctxt,
                                                     const sk_sp<VulkanDescriptorPool>& pool) {
    if (pool->descPool() == VK_NULL_HANDLE) {
        return nullptr;
    }

    VkDescriptorSet descSet;
    VkDescriptorSetAllocateInfo dsAllocateInfo = {};
    dsAllocateInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    dsAllocateInfo.descriptorPool = pool->descPool();
    dsAllocateInfo.descriptorSetCount = 1;
    dsAllocateInfo.pSetLayouts = pool->descSetLayout();

    VkResult result;
    VULKAN_CALL_RESULT(
            ctxt, result, AllocateDescriptorSets(ctxt->device(), &dsAllocateInfo, &descSet));
    if (result != VK_SUCCESS) {
        if (skia_rs_graphite_vk_exec_should_leak_pool_on_error(
                    ctxt->vulkanCaps().mustLeakDescriptorPoolOnError(),
                    static_cast<int32_t>(result))) {
            pool->markLeaked();
        }
        return nullptr;
    }
    return sk_sp<VulkanDescriptorSet>(new VulkanDescriptorSet(ctxt, descSet, pool));
}

VulkanDescriptorSet::VulkanDescriptorSet(const VulkanSharedContext* ctxt,
                                         VkDescriptorSet set,
                                         sk_sp<VulkanDescriptorPool> pool)
        : Resource(ctxt,
                   Ownership::kOwned,
                   /*gpuMemorySize=*/0,
                   /*label=*/{},
                   /*reusableRequiresPurgeable=*/true)
        , fDescSet(set)
        , fPool(pool) {
    fPool->ref();
}

void VulkanDescriptorSet::freeGpuData() {
    fPool->unref();
}

}  // namespace skgpu::graphite
