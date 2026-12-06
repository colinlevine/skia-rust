/*
 * Copyright 2025 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for VulkanSpirvTransforms, VulkanPrecompileShader,
// VulkanDescriptorPool, VulkanDescriptorSet with direct Vulkan execution in Rust.

#include "include/private/SkAssert.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanDescriptorPool.h"
#include "src/gpu/graphite/vk/VulkanDescriptorSet.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanSpirvTransforms.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_graphite_vk_exec.h"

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
#include <type_traits>

namespace {

#ifndef SKIA_RS_U_template_class_H_uint64_t_anonymous_vk_to_u64_H_b32aa1
#define SKIA_RS_U_template_class_H_uint64_t_anonymous_vk_to_u64_H_b32aa1
template <typename H> inline uint64_t vk_to_u64(H h) {
    if constexpr (std::is_pointer_v<H>) { return reinterpret_cast<uintptr_t>(h); }
    else { return static_cast<uint64_t>(h); }
}
#endif
#ifndef SKIA_RS_U_template_class_H_H_anonymous_u64_to_vk_uint64_t_6a4072
#define SKIA_RS_U_template_class_H_H_anonymous_u64_to_vk_uint64_t_6a4072
template <typename H> inline H u64_to_vk(uint64_t v) {
    if constexpr (std::is_pointer_v<H>) { return reinterpret_cast<H>(static_cast<uintptr_t>(v)); }
    else { return static_cast<H>(v); }
}
#endif

#ifndef SKIA_RS_U_bool_anonymous_vk_check_result_cb_void_int32_t_c_d40754
#define SKIA_RS_U_bool_anonymous_vk_check_result_cb_void_int32_t_c_d40754
bool vk_check_result_cb(void* ctx, int32_t res, const char* op, bool logOnErr) {
    auto* sc = static_cast<const skgpu::graphite::VulkanSharedContext*>(ctx);
    VkResult vkRes = static_cast<VkResult>(res);
    if (logOnErr) {
        SkASSERT(VK_SUCCESS == vkRes || VK_ERROR_DEVICE_LOST == vkRes);
        VULKAN_LOG_IF_NOT_SUCCESS(sc, vkRes, "%s", op ? op : "");
    }
    return sc->checkVkResult(vkRes);
}
#endif

#ifndef SKIA_RS_U_struct_anonymous_GrVkCtx_c82ec8
#define SKIA_RS_U_struct_anonymous_GrVkCtx_c82ec8
struct GrVkCtx {
    SkiaRsVkDeviceCtx c;
    explicit GrVkCtx(const skgpu::graphite::VulkanSharedContext* sc)
            : c{&sc->interface()->fFunctions, sc->device(),
                const_cast<skgpu::graphite::VulkanSharedContext*>(sc), vk_check_result_cb} {}
    operator const SkiaRsVkDeviceCtx*() const { return &c; }
};
#endif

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
    if (skia_rs_graphite_vk_exec_transform_spirv(spirv.fBinary.data(), spirv.fBinary.size(),
                                                 options.fMultisampleInputLoad,
                                                 &outPtr, &outLen)) {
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
    FfiVulkanYcbcrPrecompilePlan plan{};
    if (!skia_rs_graphite_vk_exec_plan_ycbcr_precompile_shader(
                YCbCrConversionInfo.isValid(), &plan) || !plan.valid) {
        return nullptr;
    }
    auto shader = sk_make_sp<PrecompileImageShader>(shaderFlags, colorInfos, tileModes, plan.raw);
    shader->setImmutableSamplerInfo(
            VulkanYcbcrConversion::ToImmutableSamplerInfo(YCbCrConversionInfo));
    return plan.wrap_in_local_matrix ? PrecompileShaders::LocalMatrix({{std::move(shader)}})
                                     : std::move(shader);
}
#endif

// ============================================================================
// VulkanDescriptorPool & VulkanDescriptorSet
// ============================================================================

sk_sp<VulkanDescriptorPool> VulkanDescriptorPool::Make(
        const VulkanSharedContext* context,
        SkSpan<const DescriptorData> requestedDescCounts,
        VkDescriptorSetLayout layout,
        uint32_t numSets) {
    if (requestedDescCounts.empty() || numSets == 0) { return nullptr; }
    skia_private::STArray<kDescriptorTypeCount, FfiDescriptorDataInput> ffiDescs;
    ffiDescs.reserve_exact(requestedDescCounts.size());
    for (const DescriptorData& desc : requestedDescCounts) {
        ffiDescs.push_back({static_cast<uint8_t>(desc.fType),
                            static_cast<uint8_t>(desc.fPipelineStageFlags.value()),
                            desc.fBindingIndex, desc.fCount});
    }
    uint64_t rawPool = 0;
    if (!skia_rs_graphite_vk_exec_create_descriptor_pool(
                GrVkCtx(context), ffiDescs.data(), ffiDescs.size(), numSets, &rawPool)) {
        return nullptr;
    }
    return sk_sp<VulkanDescriptorPool>(
            new VulkanDescriptorPool(context, u64_to_vk<VkDescriptorPool>(rawPool), layout));
}

VulkanDescriptorPool::VulkanDescriptorPool(const VulkanSharedContext* context,
                                           VkDescriptorPool pool,
                                           VkDescriptorSetLayout layout)
        : fSharedContext(context), fDescPool(pool), fDescSetLayout(layout) {}

VulkanDescriptorPool::~VulkanDescriptorPool() {
    skia_rs_graphite_vk_exec_destroy_descriptor_pool(
            GrVkCtx(fSharedContext), vk_to_u64(fDescPool), vk_to_u64(fDescSetLayout));
    fDescSetLayout = VK_NULL_HANDLE;
}

sk_sp<VulkanDescriptorSet> VulkanDescriptorSet::Make(const VulkanSharedContext* ctxt,
                                                     const sk_sp<VulkanDescriptorPool>& pool) {
    if (pool->descPool() == VK_NULL_HANDLE) { return nullptr; }
    uint64_t rawSet = 0;
    bool shouldLeak = false;
    if (!skia_rs_graphite_vk_exec_allocate_descriptor_set(
                GrVkCtx(ctxt), vk_to_u64(pool->descPool()), vk_to_u64(*pool->descSetLayout()),
                ctxt->vulkanCaps().mustLeakDescriptorPoolOnError(), &rawSet, &shouldLeak)) {
        if (shouldLeak) { pool->markLeaked(); }
        return nullptr;
    }
    return sk_sp<VulkanDescriptorSet>(
            new VulkanDescriptorSet(ctxt, u64_to_vk<VkDescriptorSet>(rawSet), pool));
}

VulkanDescriptorSet::VulkanDescriptorSet(const VulkanSharedContext* ctxt,
                                         VkDescriptorSet set,
                                         sk_sp<VulkanDescriptorPool> pool)
        : Resource(ctxt, Ownership::kOwned, 0, {}, true), fDescSet(set), fPool(pool) {
    fPool->ref();
}

void VulkanDescriptorSet::freeGpuData() { fPool->unref(); }

}  // namespace skgpu::graphite
