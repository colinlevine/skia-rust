/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.15 (`skia-rs-ganesh-vk-gpu`):
//   - src/gpu/ganesh/vk/GrVkResourceProvider.cpp
//   - src/gpu/ganesh/vk/GrVkContextThreadSafeProxy.cpp
//   - src/gpu/ganesh/vk/GrVkDirectContext.cpp
//   - src/gpu/ganesh/vk/GrVkGpu.cpp

#include "include/core/SkContext.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrContextThreadSafeProxy.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/vk/GrVkBackendSemaphore.h"
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "include/gpu/ganesh/vk/GrVkDirectContext.h"
#include "include/gpu/ganesh/vk/GrVkTypes.h"
#include "include/gpu/vk/VulkanBackendContext.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/gpu/vk/VulkanMemoryAllocator.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "include/private/SkAlign.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "include/private/gpu/vk/SkiaVulkan.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkContextPriv.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkRectMemcpy.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTaskGroup.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/Blend.h"
#include "src/gpu/DataUtils.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrPixmap.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrThreadSafePipelineBuilder.h"
#include "src/gpu/ganesh/SkGaneshGPUContextAdapter.h"
#include "src/gpu/ganesh/vk/GrVkBuffer.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkCommandBuffer.h"
#include "src/gpu/ganesh/vk/GrVkCommandPool.h"
#include "src/gpu/ganesh/vk/GrVkContextThreadSafeProxy.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorPool.h"
#include "src/gpu/ganesh/vk/GrVkFramebuffer.h"
#include "src/gpu/ganesh/vk/GrVkGpu.h"
#include "src/gpu/ganesh/vk/GrVkImage.h"
#include "src/gpu/ganesh/vk/GrVkOpsRenderPass.h"
#include "src/gpu/ganesh/vk/GrVkPipeline.h"
#include "src/gpu/ganesh/vk/GrVkRenderPass.h"
#include "src/gpu/ganesh/vk/GrVkRenderTarget.h"
#include "src/gpu/ganesh/vk/GrVkResourceProvider.h"
#include "src/gpu/ganesh/vk/GrVkSemaphore.h"
#include "src/gpu/ganesh/vk/GrVkTexture.h"
#include "src/gpu/ganesh/vk/GrVkTextureRenderTarget.h"
#include "src/gpu/ganesh/vk/GrVkUtil.h"
#include "src/gpu/vk/VulkanInterface.h"
#include "src/gpu/vk/VulkanMemory.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <functional>
#include <memory>
#include <numeric>
#include <thread>
#include <utility>

class GrAttachment;
class GrBackendSemaphore;
class GrManagedResource;
class GrProgramDesc;
class GrSemaphore;
class GrVkDescriptorSet;

using namespace skia_private;

#define VK_CALL(X) GR_VK_CALL(this->vkInterface(), X)
#define VK_CALL_RET(RET, X) GR_VK_CALL_RESULT(this, RET, X)

namespace {

struct FfiIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct FfiOpsRenderPassSetupPlan {
    uint32_t self_dep_flags;
    bool with_resolve;
    uint32_t load_from_resolve;
    uint32_t local_color_load_op;
    uint32_t local_color_store_op;
    uint32_t resolve_load_op;
    uint32_t resolve_store_op;
};

struct FfiCompileRenderPassPlan {
    uint32_t self_dep_flags;
    uint32_t load_from_resolve;
};

struct FfiBufferTransferBarrierPlan {
    bool needed;
    uint32_t src_access_mask;
    uint32_t dst_access_mask;
    uint32_t src_stage_flags;
    uint32_t dst_stage_flags;
};

struct FfiBufferImageCopyPlan {
    bool valid;
    uint64_t buffer_offset;
    uint32_t buffer_row_length;
    uint32_t buffer_image_height;
    int32_t image_offset_x;
    int32_t image_offset_y;
    uint32_t image_extent_w;
    uint32_t image_extent_h;
};

struct FfiReadPixelsPlan {
    bool valid;
    size_t tight_row_bytes;
    size_t trans_buffer_row_bytes;
    size_t total_buffer_size;
    uint32_t buffer_row_length;
    int32_t image_offset_x;
    int32_t image_offset_y;
    uint32_t image_extent_w;
    uint32_t image_extent_h;
};

struct FfiLinearUploadPlan {
    uint64_t offset;
    uint64_t size;
    size_t trim_row_bytes;
};

struct FfiOptimalUploadMipPlan {
    bool valid;
    size_t trim_row_bytes;
    size_t aligned_row_bytes;
    uint64_t buffer_offset;
    uint32_t buffer_row_length;
    uint32_t buffer_image_height;
};

struct FfiBackendSurfaceImagePlan {
    bool valid;
    int32_t num_mip_levels;
    int32_t sample_count;
    uint32_t usage_flags;
};

struct FfiMipLevelRange {
    uint32_t base_mip_level;
    uint32_t level_count;
};

struct FfiMipmapBlitStep {
    uint32_t src_mip_level;
    uint32_t dst_mip_level;
    int32_t src_width;
    int32_t src_height;
    int32_t dst_width;
    int32_t dst_height;
};

struct FfiXferBarrierPlan {
    uint32_t src_stage;
    uint32_t dst_stage;
    uint32_t src_access;
    uint32_t dst_access;
    bool by_region;
};

struct FfiMutableStateTransitionPlan {
    bool should_apply;
    uint32_t resolved_layout;
    uint32_t resolved_queue_family;
};

inline FfiIRect to_ffi_irect(const SkIRect& r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}

extern "C" {
bool skia_rs_ganesh_vk_gpu_rp_validate_pipeline_cache_header(const uint8_t* data,
                                                             size_t data_len,
                                                             uint32_t vendor_id,
                                                             uint32_t device_id,
                                                             const uint8_t* uuid);
size_t skia_rs_ganesh_vk_gpu_rp_clamp_pipeline_cache_size(size_t driver_size, size_t max_size);
bool skia_rs_ganesh_vk_gpu_rp_pipeline_cache_read_ok(int32_t vk_result);
size_t skia_rs_ganesh_vk_gpu_rp_compatible_probe_index(size_t offset,
                                                       size_t last_returned_index,
                                                       size_t count);

bool skia_rs_ganesh_vk_gpu_is_valid_characterization(bool is_textureable,
                                                     bool is_mipmapped,
                                                     bool is_protected,
                                                     bool vk_rt_supports_input_attachment,
                                                     bool for_vulkan_secondary_cb,
                                                     bool caps_supports_protected_content);
bool skia_rs_ganesh_vk_gpu_validate_backend_handles(bool has_instance,
                                                    bool has_physical_device,
                                                    bool has_device,
                                                    bool has_queue,
                                                    bool has_get_proc);
bool skia_rs_ganesh_vk_gpu_validate_protected_support(bool is_protected_context,
                                                      bool caps_supports_protected_content);
FfiOpsRenderPassSetupPlan skia_rs_ganesh_vk_gpu_plan_ops_rp_setup(
        uint32_t render_pass_xfer_barriers,
        bool use_msaa_surface,
        bool rt_supports_discardable_msaa,
        uint32_t color_load_op,
        uint32_t color_store_op);
FfiCompileRenderPassPlan skia_rs_ganesh_vk_gpu_plan_compile_rp(
        uint32_t render_pass_barriers,
        bool program_will_use_discardable_msaa,
        uint32_t color_load_op);
size_t skia_rs_ganesh_vk_gpu_rp_stencil_clear_index(bool has_resolve_attachment);
bool skia_rs_ganesh_vk_gpu_should_skip_empty_submit(bool cb_has_work,
                                                    bool sync_cpu,
                                                    size_t signal_sem_count,
                                                    size_t wait_sem_count);
uint32_t skia_rs_ganesh_vk_gpu_classify_vk_result(int32_t vk_result, bool already_device_lost);
bool skia_rs_ganesh_vk_gpu_should_sleep_after_queue_wait(bool sleep_after_lost_device_wait,
                                                         int32_t wait_result,
                                                         bool is_device_lost);
bool skia_rs_ganesh_vk_gpu_validate_buffer_access(uint32_t buffer_type, uint32_t access_pattern);
FfiBufferTransferBarrierPlan skia_rs_ganesh_vk_gpu_plan_buffer_transfer_barrier(
        uint32_t intended_type, bool after);
FfiBufferImageCopyPlan skia_rs_ganesh_vk_gpu_plan_transfer_pixels_to(size_t bpp,
                                                                     size_t backend_bpp,
                                                                     size_t row_bytes_alignment,
                                                                     size_t buffer_offset,
                                                                     size_t row_bytes,
                                                                     FfiIRect rect);
FfiBufferImageCopyPlan skia_rs_ganesh_vk_gpu_plan_transfer_pixels_from(size_t bpp,
                                                                       size_t row_bytes_alignment,
                                                                       size_t offset,
                                                                       FfiIRect rect);
FfiReadPixelsPlan skia_rs_ganesh_vk_gpu_plan_read_pixels(size_t bpp,
                                                         size_t format_bytes_per_block,
                                                         size_t row_bytes_alignment,
                                                         FfiIRect rect);
FfiLinearUploadPlan skia_rs_ganesh_vk_gpu_plan_linear_upload(size_t bpp,
                                                             uint64_t row_pitch,
                                                             FfiIRect rect);
FfiOptimalUploadMipPlan skia_rs_ganesh_vk_gpu_plan_optimal_upload_mip(
        size_t bpp,
        size_t row_alignment,
        int32_t current_width,
        int32_t current_height,
        size_t slice_offset,
        size_t individual_mip_offset);
size_t skia_rs_ganesh_vk_gpu_checked_lcm(size_t a, size_t b);
int32_t skia_rs_ganesh_vk_gpu_compute_total_mip_levels(int32_t width,
                                                       int32_t height,
                                                       bool mipmapped);
bool skia_rs_ganesh_vk_gpu_check_image_info(bool has_image,
                                            bool has_memory,
                                            bool needs_allocation,
                                            uint32_t image_layout,
                                            bool supports_swapchain,
                                            uint32_t current_queue_family,
                                            uint32_t sharing_mode,
                                            uint32_t graphics_queue_index,
                                            bool has_ycbcr,
                                            bool supports_ycbcr,
                                            bool ycbcr_has_external_format,
                                            uint32_t image_usage_flags);
bool skia_rs_ganesh_vk_gpu_check_tex_image_info(uint32_t sample_count,
                                                bool has_ycbcr_external_format,
                                                uint32_t image_tiling,
                                                bool format_texturable_optimal,
                                                bool format_texturable_linear,
                                                bool supports_drm_format_modifiers,
                                                uint32_t image_usage_flags);
bool skia_rs_ganesh_vk_gpu_check_rt_image_info(bool format_renderable,
                                               bool resolve_only,
                                               uint32_t image_usage_flags);
FfiBackendSurfaceImagePlan skia_rs_ganesh_vk_gpu_plan_backend_surface_image(
        bool context_is_protected,
        bool requested_is_protected,
        bool texturable,
        bool renderable,
        bool format_texturable,
        int32_t requested_sample_cnt,
        int32_t resolved_rt_sample_cnt,
        int32_t width,
        int32_t height,
        bool mipmapped);
size_t skia_rs_ganesh_vk_gpu_compute_level_clear_ranges(uint32_t mip_levels,
                                                        uint32_t level_clear_mask,
                                                        FfiMipLevelRange* out_ranges,
                                                        size_t max_ranges);
size_t skia_rs_ganesh_vk_gpu_plan_mipmap_steps(int32_t base_width,
                                               int32_t base_height,
                                               uint32_t level_count,
                                               FfiMipmapBlitStep* out_steps,
                                               size_t max_steps);
uint32_t skia_rs_ganesh_vk_gpu_select_copy_strategy(FfiIRect src_rect,
                                                    FfiIRect dst_rect,
                                                    bool can_resolve,
                                                    bool can_copy_image,
                                                    bool can_blit);
FfiXferBarrierPlan skia_rs_ganesh_vk_gpu_plan_xfer_barrier(uint32_t barrier_type);
FfiMutableStateTransitionPlan skia_rs_ganesh_vk_gpu_plan_mutable_state_transition(
        uint32_t current_layout,
        uint32_t current_queue_family,
        uint32_t new_layout,
        uint32_t new_queue_family);
bool skia_rs_ganesh_vk_gpu_is_testing_only_tex_size(uint64_t mem_req_size);
}

}  // namespace

// ============================================================================
// 1. GrVkResourceProvider (`src/gpu/ganesh/vk/GrVkResourceProvider.cpp`)
// ============================================================================

GrVkResourceProvider::GrVkResourceProvider(GrVkGpu* gpu)
        : fGpu(gpu), fPipelineCache(VK_NULL_HANDLE) {
    fPipelineStateCache = sk_make_sp<PipelineStateCache>(gpu);
}

GrVkResourceProvider::~GrVkResourceProvider() {
    SkASSERT(fRenderPassArray.empty());
    SkASSERT(fExternalRenderPasses.empty());
    SkASSERT(fMSAALoadPipelines.empty());
    SkASSERT(VK_NULL_HANDLE == fPipelineCache);
}

VkPipelineCache GrVkResourceProvider::pipelineCache() {
    if (fPipelineCache == VK_NULL_HANDLE) {
        TRACE_EVENT0("skia.shaders", "CreatePipelineCache-GrVkResourceProvider");
        VkPipelineCacheCreateInfo createInfo;
        memset(&createInfo, 0, sizeof(VkPipelineCacheCreateInfo));
        createInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_CACHE_CREATE_INFO;
        createInfo.pNext = nullptr;
        createInfo.flags = 0;

        auto persistentCache = fGpu->getContext()->priv().getPersistentCache();
        sk_sp<SkData> cached;
        if (persistentCache) {
            uint32_t key = GrVkGpu::kPipelineCache_PersistentCacheKeyType;
            sk_sp<SkData> keyData = SkData::MakeWithoutCopy(&key, sizeof(uint32_t));
            cached = persistentCache->load(*keyData);
        }
        bool usedCached = false;
        if (cached) {
            const VkPhysicalDeviceProperties& devProps = fGpu->physicalDeviceProperties();
            if (skia_rs_ganesh_vk_gpu_rp_validate_pipeline_cache_header(
                        static_cast<const uint8_t*>(cached->data()),
                        cached->size(),
                        devProps.vendorID,
                        devProps.deviceID,
                        devProps.pipelineCacheUUID)) {
                createInfo.initialDataSize = cached->size();
                createInfo.pInitialData = cached->data();
                usedCached = true;
            }
        }
        if (!usedCached) {
            createInfo.initialDataSize = 0;
            createInfo.pInitialData = nullptr;
        }

        VkResult result;
        GR_VK_CALL_RESULT(
                fGpu, result, CreatePipelineCache(fGpu->device(), &createInfo, nullptr, &fPipelineCache));
        if (VK_SUCCESS != result) {
            fPipelineCache = VK_NULL_HANDLE;
        }
    }
    return fPipelineCache;
}

void GrVkResourceProvider::init() {
    GrVkDescriptorSetManager* dsm = GrVkDescriptorSetManager::CreateUniformManager(fGpu);
    fDescriptorSetManagers.emplace_back(dsm);
    SkASSERT(1 == fDescriptorSetManagers.size());
    fUniformDSHandle = GrVkDescriptorSetManager::Handle(0);
    dsm = GrVkDescriptorSetManager::CreateInputManager(fGpu);
    fDescriptorSetManagers.emplace_back(dsm);
    SkASSERT(2 == fDescriptorSetManagers.size());
    fInputDSHandle = GrVkDescriptorSetManager::Handle(1);
}

sk_sp<const GrVkPipeline> GrVkResourceProvider::makePipeline(
        const GrProgramInfo& programInfo,
        VkPipelineShaderStageCreateInfo* shaderStageInfo,
        int shaderStageCount,
        VkRenderPass compatibleRenderPass,
        VkPipelineLayout layout,
        uint32_t subpass) {
    return GrVkPipeline::Make(fGpu,
                              programInfo,
                              shaderStageInfo,
                              shaderStageCount,
                              compatibleRenderPass,
                              layout,
                              this->pipelineCache(),
                              subpass);
}

const GrVkRenderPass* GrVkResourceProvider::findCompatibleRenderPass(
        GrVkRenderTarget* target,
        CompatibleRPHandle* compatibleHandle,
        bool withResolve,
        bool withStencil,
        SelfDependencyFlags selfDepFlags,
        LoadFromResolve loadFromResolve) {
    GrVkRenderPass::AttachmentFlags attachmentFlags;
    GrVkRenderPass::AttachmentsDescriptor attachmentsDesc;
    if (!target->getAttachmentsDescriptor(
                &attachmentsDesc, &attachmentFlags, withResolve, withStencil)) {
        return nullptr;
    }

    return this->findCompatibleRenderPass(
            &attachmentsDesc, attachmentFlags, selfDepFlags, loadFromResolve, compatibleHandle);
}

const GrVkRenderPass* GrVkResourceProvider::findCompatibleRenderPass(
        GrVkRenderPass::AttachmentsDescriptor* desc,
        GrVkRenderPass::AttachmentFlags attachmentFlags,
        SelfDependencyFlags selfDepFlags,
        LoadFromResolve loadFromResolve,
        CompatibleRPHandle* compatibleHandle) {
    for (int i = 0; i < fRenderPassArray.size(); ++i) {
        if (fRenderPassArray[i].isCompatible(
                    *desc, attachmentFlags, selfDepFlags, loadFromResolve)) {
            const GrVkRenderPass* renderPass = fRenderPassArray[i].getCompatibleRenderPass();
            renderPass->ref();
            if (compatibleHandle) {
                *compatibleHandle = CompatibleRPHandle(i);
            }
            return renderPass;
        }
    }

    GrVkRenderPass* renderPass = GrVkRenderPass::CreateSimple(
            fGpu, desc, attachmentFlags, selfDepFlags, loadFromResolve);
    if (!renderPass) {
        return nullptr;
    }
    fRenderPassArray.emplace_back(renderPass);

    if (compatibleHandle) {
        *compatibleHandle = CompatibleRPHandle(fRenderPassArray.size() - 1);
    }
    return renderPass;
}

const GrVkRenderPass* GrVkResourceProvider::findCompatibleExternalRenderPass(
        VkRenderPass renderPass, uint32_t colorAttachmentIndex) {
    for (int i = 0; i < fExternalRenderPasses.size(); ++i) {
        if (fExternalRenderPasses[i]->isCompatibleExternalRP(renderPass)) {
            fExternalRenderPasses[i]->ref();
#ifdef SK_DEBUG
            uint32_t cachedColorIndex;
            SkASSERT(fExternalRenderPasses[i]->colorAttachmentIndex(&cachedColorIndex));
            SkASSERT(cachedColorIndex == colorAttachmentIndex);
#endif
            return fExternalRenderPasses[i];
        }
    }

    const GrVkRenderPass* newRenderPass =
            new GrVkRenderPass(fGpu, renderPass, colorAttachmentIndex);
    fExternalRenderPasses.push_back(newRenderPass);
    newRenderPass->ref();
    return newRenderPass;
}

const GrVkRenderPass* GrVkResourceProvider::findRenderPass(
        GrVkRenderTarget* target,
        const GrVkRenderPass::LoadStoreOps& colorOps,
        const GrVkRenderPass::LoadStoreOps& resolveOps,
        const GrVkRenderPass::LoadStoreOps& stencilOps,
        CompatibleRPHandle* compatibleHandle,
        bool withResolve,
        bool withStencil,
        SelfDependencyFlags selfDepFlags,
        LoadFromResolve loadFromResolve) {
    GrVkResourceProvider::CompatibleRPHandle tempRPHandle;
    GrVkResourceProvider::CompatibleRPHandle* pRPHandle =
            compatibleHandle ? compatibleHandle : &tempRPHandle;
    *pRPHandle =
            target->compatibleRenderPassHandle(withResolve, withStencil, selfDepFlags, loadFromResolve);
    if (!pRPHandle->isValid()) {
        return nullptr;
    }

    return this->findRenderPass(*pRPHandle, colorOps, resolveOps, stencilOps);
}

const GrVkRenderPass* GrVkResourceProvider::findRenderPass(
        const CompatibleRPHandle& compatibleHandle,
        const GrVkRenderPass::LoadStoreOps& colorOps,
        const GrVkRenderPass::LoadStoreOps& resolveOps,
        const GrVkRenderPass::LoadStoreOps& stencilOps) {
    SkASSERT(compatibleHandle.isValid() && compatibleHandle.toIndex() < fRenderPassArray.size());
    CompatibleRenderPassSet& compatibleSet = fRenderPassArray[compatibleHandle.toIndex()];
    const GrVkRenderPass* renderPass =
            compatibleSet.getRenderPass(fGpu, colorOps, resolveOps, stencilOps);
    if (!renderPass) {
        return nullptr;
    }
    renderPass->ref();
    return renderPass;
}

GrVkDescriptorPool* GrVkResourceProvider::findOrCreateCompatibleDescriptorPool(
        VkDescriptorType type, uint32_t count) {
    return GrVkDescriptorPool::Create(fGpu, type, count);
}

GrVkSampler* GrVkResourceProvider::findOrCreateCompatibleSampler(
        GrSamplerState params, const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    GrVkSampler* sampler = fSamplers.find(GrVkSampler::GenerateKey(params, ycbcrInfo));
    if (!sampler) {
        sampler = GrVkSampler::Create(fGpu, params, ycbcrInfo);
        if (!sampler) {
            return nullptr;
        }
        fSamplers.add(sampler);
    }
    SkASSERT(sampler);
    sampler->ref();
    return sampler;
}

GrVkSamplerYcbcrConversion* GrVkResourceProvider::findOrCreateCompatibleSamplerYcbcrConversion(
        const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    GrVkSamplerYcbcrConversion* ycbcrConversion =
            fYcbcrConversions.find(GrVkSamplerYcbcrConversion::GenerateKey(ycbcrInfo));
    if (!ycbcrConversion) {
        ycbcrConversion = GrVkSamplerYcbcrConversion::Create(fGpu, ycbcrInfo);
        if (!ycbcrConversion) {
            return nullptr;
        }
        fYcbcrConversions.add(ycbcrConversion);
    }
    SkASSERT(ycbcrConversion);
    ycbcrConversion->ref();
    return ycbcrConversion;
}

GrVkPipelineState* GrVkResourceProvider::findOrCreateCompatiblePipelineState(
        GrRenderTarget* renderTarget,
        const GrProgramInfo& programInfo,
        VkRenderPass compatibleRenderPass,
        bool overrideSubpassForResolveLoad) {
    return fPipelineStateCache->findOrCreatePipelineState(
            renderTarget, programInfo, compatibleRenderPass, overrideSubpassForResolveLoad);
}

GrVkPipelineState* GrVkResourceProvider::findOrCreateCompatiblePipelineState(
        const GrProgramDesc& desc,
        const GrProgramInfo& programInfo,
        VkRenderPass compatibleRenderPass,
        GrThreadSafePipelineBuilder::Stats::ProgramCacheResult* stat) {
    auto tmp = fPipelineStateCache->findOrCreatePipelineState(
            desc, programInfo, compatibleRenderPass, stat);
    if (!tmp) {
        fPipelineStateCache->stats()->incNumPreCompilationFailures();
    } else {
        fPipelineStateCache->stats()->incNumPreProgramCacheResult(*stat);
    }
    return tmp;
}

sk_sp<const GrVkPipeline> GrVkResourceProvider::findOrCreateMSAALoadPipeline(
        const GrVkRenderPass& renderPass,
        int numSamples,
        VkPipelineShaderStageCreateInfo* shaderStageInfo,
        VkPipelineLayout pipelineLayout) {
    sk_sp<const GrVkPipeline> pipeline;
    for (int i = 0; i < fMSAALoadPipelines.size() && !pipeline; ++i) {
        if (fMSAALoadPipelines[i].fRenderPass->isCompatible(renderPass)) {
            pipeline = fMSAALoadPipelines[i].fPipeline;
        }
    }
    if (!pipeline) {
        pipeline = GrVkPipeline::Make(fGpu,
                                      /*vertexAttribs=*/GrGeometryProcessor::AttributeSet(),
                                      /*instanceAttribs=*/GrGeometryProcessor::AttributeSet(),
                                      GrPrimitiveType::kTriangleStrip,
                                      kTopLeft_GrSurfaceOrigin,
                                      GrStencilSettings(),
                                      numSamples,
                                      /*isHWantialiasState=*/false,
                                      skgpu::BlendInfo(),
                                      /*isWireframe=*/false,
                                      /*useConservativeRaster=*/false,
                                      /*subpass=*/0,
                                      shaderStageInfo,
                                      /*shaderStageCount=*/2,
                                      renderPass.vkRenderPass(),
                                      pipelineLayout,
                                      /*ownsLayout=*/false,
                                      this->pipelineCache());
        if (!pipeline) {
            return nullptr;
        }
        fMSAALoadPipelines.push_back({pipeline, &renderPass});
    }
    SkASSERT(pipeline);
    return pipeline;
}

void GrVkResourceProvider::getZeroSamplerDescriptorSetHandle(
        GrVkDescriptorSetManager::Handle* handle) {
    SkASSERT(handle);
    for (int i = 0; i < fDescriptorSetManagers.size(); ++i) {
        if (fDescriptorSetManagers[i]->isZeroSampler()) {
            *handle = GrVkDescriptorSetManager::Handle(i);
            return;
        }
    }

    GrVkDescriptorSetManager* dsm = GrVkDescriptorSetManager::CreateZeroSamplerManager(fGpu);
    fDescriptorSetManagers.emplace_back(dsm);
    *handle = GrVkDescriptorSetManager::Handle(fDescriptorSetManagers.size() - 1);
}

void GrVkResourceProvider::getSamplerDescriptorSetHandle(VkDescriptorType type,
                                                         const GrVkUniformHandler& uniformHandler,
                                                         GrVkDescriptorSetManager::Handle* handle) {
    SkASSERT(handle);
    SkASSERT(VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER == type ||
             VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER == type);
    for (int i = 0; i < fDescriptorSetManagers.size(); ++i) {
        if (fDescriptorSetManagers[i]->isCompatible(type, &uniformHandler)) {
            *handle = GrVkDescriptorSetManager::Handle(i);
            return;
        }
    }

    GrVkDescriptorSetManager* dsm =
            GrVkDescriptorSetManager::CreateSamplerManager(fGpu, type, uniformHandler);
    fDescriptorSetManagers.emplace_back(dsm);
    *handle = GrVkDescriptorSetManager::Handle(fDescriptorSetManagers.size() - 1);
}

VkDescriptorSetLayout GrVkResourceProvider::getUniformDSLayout() const {
    SkASSERT(fUniformDSHandle.isValid());
    return fDescriptorSetManagers[fUniformDSHandle.toIndex()]->layout();
}

VkDescriptorSetLayout GrVkResourceProvider::getInputDSLayout() const {
    SkASSERT(fInputDSHandle.isValid());
    return fDescriptorSetManagers[fInputDSHandle.toIndex()]->layout();
}

VkDescriptorSetLayout GrVkResourceProvider::getSamplerDSLayout(
        const GrVkDescriptorSetManager::Handle& handle) const {
    SkASSERT(handle.isValid());
    return fDescriptorSetManagers[handle.toIndex()]->layout();
}

const GrVkDescriptorSet* GrVkResourceProvider::getUniformDescriptorSet() {
    SkASSERT(fUniformDSHandle.isValid());
    return fDescriptorSetManagers[fUniformDSHandle.toIndex()]->getDescriptorSet(fGpu,
                                                                                fUniformDSHandle);
}

const GrVkDescriptorSet* GrVkResourceProvider::getInputDescriptorSet() {
    SkASSERT(fInputDSHandle.isValid());
    return fDescriptorSetManagers[fInputDSHandle.toIndex()]->getDescriptorSet(fGpu, fInputDSHandle);
}

const GrVkDescriptorSet* GrVkResourceProvider::getSamplerDescriptorSet(
        const GrVkDescriptorSetManager::Handle& handle) {
    SkASSERT(handle.isValid());
    return fDescriptorSetManagers[handle.toIndex()]->getDescriptorSet(fGpu, handle);
}

void GrVkResourceProvider::recycleDescriptorSet(const GrVkDescriptorSet* descSet,
                                                const GrVkDescriptorSetManager::Handle& handle) {
    SkASSERT(descSet);
    SkASSERT(handle.isValid());
    int managerIdx = handle.toIndex();
    SkASSERT(managerIdx < fDescriptorSetManagers.size());
    fDescriptorSetManagers[managerIdx]->recycleDescriptorSet(descSet);
}

GrVkCommandPool* GrVkResourceProvider::findOrCreateCommandPool() {
    GrVkCommandPool* result;
    if (!fAvailableCommandPools.empty()) {
        result = fAvailableCommandPools.back();
        fAvailableCommandPools.pop_back();
    } else {
        result = GrVkCommandPool::Create(fGpu);
        if (!result) {
            return nullptr;
        }
    }
    SkASSERT(result->unique());
    SkDEBUGCODE(for (const GrVkCommandPool* pool : fActiveCommandPools) {
        SkASSERT(pool != result);
    } for (const GrVkCommandPool* pool : fAvailableCommandPools) { SkASSERT(pool != result); })
    fActiveCommandPools.push_back(result);
    result->ref();
    return result;
}

void GrVkResourceProvider::checkCommandBuffers() {
    for (int i = fActiveCommandPools.size() - 1; !fActiveCommandPools.empty() && i >= 0; --i) {
        GrVkCommandPool* pool = fActiveCommandPools[i];
        if (!pool->isOpen()) {
            GrVkPrimaryCommandBuffer* buffer = pool->getPrimaryCommandBuffer();
            if (buffer->finished(fGpu)) {
                fActiveCommandPools.removeShuffle(i);
                SkASSERT(pool->unique());
                pool->reset(fGpu);
                if (fGpu->disconnected()) {
                    pool->unref();
                    return;
                }
                fAvailableCommandPools.push_back(pool);
            }
        }
    }
}

void GrVkResourceProvider::forceSyncAllCommandBuffers() {
    for (int i = fActiveCommandPools.size() - 1; !fActiveCommandPools.empty() && i >= 0; --i) {
        GrVkCommandPool* pool = fActiveCommandPools[i];
        if (!pool->isOpen()) {
            GrVkPrimaryCommandBuffer* buffer = pool->getPrimaryCommandBuffer();
            buffer->forceSync(fGpu);
        }
    }
}

void GrVkResourceProvider::addFinishedProcToActiveCommandBuffers(
        sk_sp<skgpu::RefCntedCallback> finishedCallback) {
    for (int i = 0; i < fActiveCommandPools.size(); ++i) {
        GrVkCommandPool* pool = fActiveCommandPools[i];
        GrVkPrimaryCommandBuffer* buffer = pool->getPrimaryCommandBuffer();
        buffer->addFinishedProc(finishedCallback);
    }
}

void GrVkResourceProvider::destroyResources() {
    SkTaskGroup* taskGroup = fGpu->getContext()->priv().getTaskGroup();
    if (taskGroup) {
        taskGroup->wait();
    }

    fMSAALoadPipelines.clear();

    for (int i = 0; i < fRenderPassArray.size(); ++i) {
        fRenderPassArray[i].releaseResources();
    }
    fRenderPassArray.clear();

    for (int i = 0; i < fExternalRenderPasses.size(); ++i) {
        fExternalRenderPasses[i]->unref();
    }
    fExternalRenderPasses.clear();

    fSamplers.foreach([&](auto* elt) { elt->unref(); });
    fSamplers.reset();

    fYcbcrConversions.foreach([&](auto* elt) { elt->unref(); });
    fYcbcrConversions.reset();

    fPipelineStateCache->release();

    GR_VK_CALL(fGpu->vkInterface(), DestroyPipelineCache(fGpu->device(), fPipelineCache, nullptr));
    fPipelineCache = VK_NULL_HANDLE;

    for (GrVkCommandPool* pool : fActiveCommandPools) {
        SkASSERT(pool->unique());
        pool->unref();
    }
    fActiveCommandPools.clear();

    for (GrVkCommandPool* pool : fAvailableCommandPools) {
        SkASSERT(pool->unique());
        pool->unref();
    }
    fAvailableCommandPools.clear();

    for (int i = 0; i < fDescriptorSetManagers.size(); ++i) {
        fDescriptorSetManagers[i]->release(fGpu);
    }
    fDescriptorSetManagers.clear();
}

void GrVkResourceProvider::releaseUnlockedBackendObjects() {
    for (GrVkCommandPool* pool : fAvailableCommandPools) {
        SkASSERT(pool->unique());
        pool->unref();
    }
    fAvailableCommandPools.clear();
}

void GrVkResourceProvider::storePipelineCacheData(size_t maxSize) {
    if (this->pipelineCache() == VK_NULL_HANDLE) {
        return;
    }
    size_t dataSize = 0;
    VkResult result;
    GR_VK_CALL_RESULT(
            fGpu, result, GetPipelineCacheData(fGpu->device(), this->pipelineCache(), &dataSize, nullptr));
    if (result != VK_SUCCESS) {
        return;
    }

    dataSize = skia_rs_ganesh_vk_gpu_rp_clamp_pipeline_cache_size(dataSize, maxSize);

    std::unique_ptr<uint8_t[]> data(new uint8_t[dataSize]);

    GR_VK_CALL_RESULT_NOCHECK(
            fGpu,
            result,
            GetPipelineCacheData(
                    fGpu->device(), this->pipelineCache(), &dataSize, (void*)data.get()));
    fGpu->checkVkResult(result);
    if (!skia_rs_ganesh_vk_gpu_rp_pipeline_cache_read_ok(static_cast<int32_t>(result))) {
        SkDebugf("%s: vkGetPipelineCacheData: failed vulkan call (%d)", __func__, result);
        return;
    }

    uint32_t key = GrVkGpu::kPipelineCache_PersistentCacheKeyType;
    sk_sp<SkData> keyData = SkData::MakeWithoutCopy(&key, sizeof(uint32_t));

    fGpu->getContext()->priv().getPersistentCache()->store(
            *keyData, *SkData::MakeWithoutCopy(data.get(), dataSize), SkString("VkPipelineCache"));
}

GrVkResourceProvider::CompatibleRenderPassSet::CompatibleRenderPassSet(GrVkRenderPass* renderPass)
        : fLastReturnedIndex(0) {
    renderPass->ref();
    fRenderPasses.push_back(renderPass);
}

bool GrVkResourceProvider::CompatibleRenderPassSet::isCompatible(
        const GrVkRenderPass::AttachmentsDescriptor& attachmentsDescriptor,
        GrVkRenderPass::AttachmentFlags attachmentFlags,
        SelfDependencyFlags selfDepFlags,
        LoadFromResolve loadFromResolve) const {
    SkASSERT(fRenderPasses[0]);
    return fRenderPasses[0]->isCompatible(
            attachmentsDescriptor, attachmentFlags, selfDepFlags, loadFromResolve);
}

GrVkRenderPass* GrVkResourceProvider::CompatibleRenderPassSet::getRenderPass(
        GrVkGpu* gpu,
        const GrVkRenderPass::LoadStoreOps& colorOps,
        const GrVkRenderPass::LoadStoreOps& resolveOps,
        const GrVkRenderPass::LoadStoreOps& stencilOps) {
    for (int i = 0; i < fRenderPasses.size(); ++i) {
        int idx = static_cast<int>(skia_rs_ganesh_vk_gpu_rp_compatible_probe_index(
                static_cast<size_t>(i),
                static_cast<size_t>(fLastReturnedIndex),
                static_cast<size_t>(fRenderPasses.size())));
        if (fRenderPasses[idx]->equalLoadStoreOps(colorOps, resolveOps, stencilOps)) {
            fLastReturnedIndex = idx;
            return fRenderPasses[idx];
        }
    }
    GrVkRenderPass* renderPass = GrVkRenderPass::Create(
            gpu, *this->getCompatibleRenderPass(), colorOps, resolveOps, stencilOps);
    if (!renderPass) {
        return nullptr;
    }
    fRenderPasses.push_back(renderPass);
    fLastReturnedIndex = fRenderPasses.size() - 1;
    return renderPass;
}

void GrVkResourceProvider::CompatibleRenderPassSet::releaseResources() {
    for (int i = 0; i < fRenderPasses.size(); ++i) {
        if (fRenderPasses[i]) {
            fRenderPasses[i]->unref();
            fRenderPasses[i] = nullptr;
        }
    }
}

// ============================================================================
// 2. GrVkContextThreadSafeProxy (`src/gpu/ganesh/vk/GrVkContextThreadSafeProxy.cpp`)
// ============================================================================

GrVkContextThreadSafeProxy::GrVkContextThreadSafeProxy(const GrContextOptions& opts)
        : GrContextThreadSafeProxy(GrBackendApi::kVulkan, opts) {}

bool GrVkContextThreadSafeProxy::isValidCharacterizationForVulkan(
        sk_sp<const GrCaps> caps,
        bool isTextureable,
        skgpu::Mipmapped isMipmapped,
        skgpu::Protected isProtected,
        bool vkRTSupportsInputAttachment,
        bool forVulkanSecondaryCommandBuffer) {
    const GrVkCaps* vkCaps = (const GrVkCaps*)caps.get();
    return skia_rs_ganesh_vk_gpu_is_valid_characterization(
            isTextureable,
            isMipmapped == skgpu::Mipmapped::kYes,
            isProtected == skgpu::Protected::kYes,
            vkRTSupportsInputAttachment,
            forVulkanSecondaryCommandBuffer,
            vkCaps->supportsProtectedContent());
}

// ============================================================================
// 3. GrVkDirectContext (`src/gpu/ganesh/vk/GrVkDirectContext.cpp`)
// ============================================================================

namespace GrDirectContexts {
sk_sp<GrDirectContext> MakeVulkan(const skgpu::VulkanBackendContext& backendContext) {
    GrContextOptions defaultOptions;
    return MakeVulkan(backendContext, defaultOptions);
}

sk_sp<GrDirectContext> MakeVulkan(const skgpu::VulkanBackendContext& backendContext,
                                  const GrContextOptions& options) {
    auto direct = GrDirectContextPriv::Make(
            GrBackendApi::kVulkan, options, sk_make_sp<GrVkContextThreadSafeProxy>(options));

    GrDirectContextPriv::SetGpu(direct, GrVkGpu::Make(backendContext, options, direct.get()));
    if (!GrDirectContextPriv::Init(direct)) {
        return nullptr;
    }

    return direct;
}
}  // namespace GrDirectContexts

namespace SkContexts {

std::unique_ptr<SkContext> MakeGanesh(const skgpu::VulkanBackendContext& vkContext,
                                      const SkContextOptions& contextOptions,
                                      const GrContextOptions& grOptions) {
    auto direct = GrDirectContexts::MakeVulkan(vkContext, grOptions);
    if (!direct) {
        return nullptr;
    }
    return SkContextCtorAccessor::MakeContext(
            contextOptions, std::make_unique<SkGaneshGPUContextAdapter>(std::move(direct)));
}

}  // namespace SkContexts

// ============================================================================
// 4. GrVkGpu (`src/gpu/ganesh/vk/GrVkGpu.cpp`)
// ============================================================================

std::unique_ptr<GrGpu> GrVkGpu::Make(const skgpu::VulkanBackendContext& backendContext,
                                     const GrContextOptions& options,
                                     GrDirectContext* direct) {
    if (!skia_rs_ganesh_vk_gpu_validate_backend_handles(
                backendContext.fInstance != VK_NULL_HANDLE,
                backendContext.fPhysicalDevice != VK_NULL_HANDLE,
                backendContext.fDevice != VK_NULL_HANDLE,
                backendContext.fQueue != VK_NULL_HANDLE,
                static_cast<bool>(backendContext.fGetProc))) {
        return nullptr;
    }

    skgpu::VulkanExtensions ext;
    const skgpu::VulkanExtensions* extensions = &ext;
    if (backendContext.fVkExtensions) {
        extensions = backendContext.fVkExtensions;
    }

    uint32_t instanceVersion = 0;
    uint32_t physDevVersion = 0;
    sk_sp<const skgpu::VulkanInterface> interface =
            skgpu::MakeInterface(backendContext, extensions, &instanceVersion, &physDevVersion);
    if (!interface) {
        return nullptr;
    }

    sk_sp<GrVkCaps> caps;
    if (backendContext.fDeviceFeatures2) {
        caps.reset(new GrVkCaps(options,
                                interface.get(),
                                backendContext.fPhysicalDevice,
                                *backendContext.fDeviceFeatures2,
                                instanceVersion,
                                physDevVersion,
                                *extensions,
                                backendContext.fProtectedContext));
    } else if (backendContext.fDeviceFeatures) {
        VkPhysicalDeviceFeatures2 features2;
        features2.pNext = nullptr;
        features2.features = *backendContext.fDeviceFeatures;
        caps.reset(new GrVkCaps(options,
                                interface.get(),
                                backendContext.fPhysicalDevice,
                                features2,
                                instanceVersion,
                                physDevVersion,
                                *extensions,
                                backendContext.fProtectedContext));
    } else {
        VkPhysicalDeviceFeatures2 features;
        memset(&features, 0, sizeof(VkPhysicalDeviceFeatures2));
        caps.reset(new GrVkCaps(options,
                                interface.get(),
                                backendContext.fPhysicalDevice,
                                features,
                                instanceVersion,
                                physDevVersion,
                                *extensions,
                                backendContext.fProtectedContext));
    }

    if (!caps) {
        return nullptr;
    }

    sk_sp<skgpu::VulkanMemoryAllocator> memoryAllocator = backendContext.fMemoryAllocator;
    if (!memoryAllocator) {
        SkDEBUGFAIL("No supplied vulkan memory allocator and unable to create one internally.");
        return nullptr;
    }

    std::unique_ptr<GrVkGpu> vkGpu(new GrVkGpu(direct,
                                               backendContext,
                                               std::move(caps),
                                               interface,
                                               instanceVersion,
                                               physDevVersion,
                                               std::move(memoryAllocator)));
    if (!skia_rs_ganesh_vk_gpu_validate_protected_support(
                backendContext.fProtectedContext == GrProtected::kYes,
                vkGpu->vkCaps().supportsProtectedContent())) {
        return nullptr;
    }
    return vkGpu;
}

GrVkGpu::GrVkGpu(GrDirectContext* direct,
                 const skgpu::VulkanBackendContext& backendContext,
                 sk_sp<GrVkCaps> caps,
                 sk_sp<const skgpu::VulkanInterface> interface,
                 uint32_t instanceVersion,
                 uint32_t physicalDeviceVersion,
                 sk_sp<skgpu::VulkanMemoryAllocator> memoryAllocator)
        : INHERITED(direct)
        , fInterface(std::move(interface))
        , fMemoryAllocator(std::move(memoryAllocator))
        , fVkCaps(std::move(caps))
        , fPhysicalDevice(backendContext.fPhysicalDevice)
        , fDevice(backendContext.fDevice)
        , fQueue(backendContext.fQueue)
        , fQueueIndex(backendContext.fGraphicsQueueIndex)
        , fResourceProvider(this)
        , fStagingBufferManager(this)
        , fDisconnected(false)
        , fHasNewVkPipelineCacheData(false)
        , fProtectedContext(backendContext.fProtectedContext)
        , fDeviceLostContext(backendContext.fDeviceLostContext)
        , fDeviceLostProc(backendContext.fDeviceLostProc) {
    SkASSERT(fMemoryAllocator);

    this->initCaps(fVkCaps);

    VK_CALL(GetPhysicalDeviceProperties(backendContext.fPhysicalDevice, &fPhysDevProps));
    VK_CALL(GetPhysicalDeviceMemoryProperties(backendContext.fPhysicalDevice, &fPhysDevMemProps));

    fResourceProvider.init();

    fMainCmdPool.reset(fResourceProvider.findOrCreateCommandPool());
    if (fMainCmdPool) {
        fMainCmdBuffer = fMainCmdPool->getPrimaryCommandBuffer();
        SkASSERT(this->currentCommandBuffer());
        this->currentCommandBuffer()->begin(this);
    }
}

void GrVkGpu::destroyResources() {
    fCachedOpsRenderPass.reset();
    if (fMainCmdPool) {
        fMainCmdPool->getPrimaryCommandBuffer()->end(this, /*abandoningBuffer=*/true);
        fMainCmdPool->close();
    }

    this->finishOutstandingGpuWork();

    fMainCmdBuffer = nullptr;
    fMainCmdPool.reset();

    for (int i = 0; i < fSemaphoresToWaitOn.size(); ++i) {
        fSemaphoresToWaitOn[i]->unref();
    }
    fSemaphoresToWaitOn.clear();

    for (int i = 0; i < fSemaphoresToSignal.size(); ++i) {
        fSemaphoresToSignal[i]->unref();
    }
    fSemaphoresToSignal.clear();

    fStagingBufferManager.reset();

    fMSAALoadManager.destroyResources(this);

    fResourceProvider.destroyResources();
}

GrVkGpu::~GrVkGpu() {
    if (!fDisconnected) {
        this->destroyResources();
    }
    fMemoryAllocator.reset();
}

void GrVkGpu::disconnect(DisconnectType type) {
    INHERITED::disconnect(type);
    if (!fDisconnected) {
        this->destroyResources();

        fSemaphoresToWaitOn.clear();
        fSemaphoresToSignal.clear();
        fMainCmdBuffer = nullptr;
        fDisconnected = true;
    }
}

GrThreadSafePipelineBuilder* GrVkGpu::pipelineBuilder() {
    return fResourceProvider.pipelineStateCache();
}

sk_sp<GrThreadSafePipelineBuilder> GrVkGpu::refPipelineBuilder() {
    return fResourceProvider.refPipelineStateCache();
}

GrOpsRenderPass* GrVkGpu::onGetOpsRenderPass(
        GrRenderTarget* rt,
        bool useMSAASurface,
        GrAttachment* stencil,
        GrSurfaceOrigin origin,
        const SkIRect& bounds,
        const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
        const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo,
        const TArray<GrSurfaceProxy*, true>& sampledProxies,
        GrXferBarrierFlags renderPassXferBarriers) {
    if (!fCachedOpsRenderPass) {
        fCachedOpsRenderPass = std::make_unique<GrVkOpsRenderPass>(this);
    }

    GrVkRenderTarget* vkRT = static_cast<GrVkRenderTarget*>(rt);

    SkASSERT(!useMSAASurface || rt->numSamples() > 1 ||
             (this->vkCaps().supportsDiscardableMSAAForDMSAA() && vkRT->resolveAttachment() &&
              vkRT->resolveAttachment()->supportsInputAttachmentUsage()));

    FfiOpsRenderPassSetupPlan plan = skia_rs_ganesh_vk_gpu_plan_ops_rp_setup(
            static_cast<uint32_t>(renderPassXferBarriers),
            useMSAASurface,
            this->vkCaps().renderTargetSupportsDiscardableMSAA(vkRT),
            static_cast<uint32_t>(colorInfo.fLoadOp),
            static_cast<uint32_t>(colorInfo.fStoreOp));

    auto selfDepFlags = static_cast<GrVkRenderPass::SelfDependencyFlags>(plan.self_dep_flags);
    auto loadFromResolve = static_cast<GrVkRenderPass::LoadFromResolve>(plan.load_from_resolve);

    GrOpsRenderPass::LoadAndStoreInfo localColorInfo = colorInfo;
    localColorInfo.fLoadOp = static_cast<GrLoadOp>(plan.local_color_load_op);
    localColorInfo.fStoreOp = static_cast<GrStoreOp>(plan.local_color_store_op);

    GrOpsRenderPass::LoadAndStoreInfo resolveInfo{
            static_cast<GrLoadOp>(plan.resolve_load_op),
            static_cast<GrStoreOp>(plan.resolve_store_op),
            {},
    };

    sk_sp<GrVkFramebuffer> framebuffer;
    if (vkRT->wrapsSecondaryCommandBuffer()) {
        framebuffer = vkRT->externalFramebuffer();
    } else {
        auto fb = vkRT->getFramebuffer(
                plan.with_resolve, SkToBool(stencil), selfDepFlags, loadFromResolve);
        framebuffer = sk_ref_sp(fb);
    }
    if (!framebuffer) {
        return nullptr;
    }

    if (!fCachedOpsRenderPass->set(rt,
                                   std::move(framebuffer),
                                   origin,
                                   bounds,
                                   localColorInfo,
                                   stencilInfo,
                                   resolveInfo,
                                   selfDepFlags,
                                   loadFromResolve,
                                   sampledProxies)) {
        return nullptr;
    }
    return fCachedOpsRenderPass.get();
}

bool GrVkGpu::submitCommandBuffer(const GrSubmitInfo& submitInfo) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    if (!this->currentCommandBuffer()) {
        return false;
    }
    SkASSERT(!fCachedOpsRenderPass || !fCachedOpsRenderPass->isActive());

    if (skia_rs_ganesh_vk_gpu_should_skip_empty_submit(
                this->currentCommandBuffer()->hasWork(),
                submitInfo.fSync == GrSyncCpu::kYes,
                static_cast<size_t>(fSemaphoresToSignal.size()),
                static_cast<size_t>(fSemaphoresToWaitOn.size()))) {
        this->currentCommandBuffer()->callFinishedProcs();
        SkASSERT(fDrawables.empty());
        fResourceProvider.checkCommandBuffers();
        return true;
    }

    fMainCmdBuffer->end(this);
    SkASSERT(fMainCmdPool);
    fMainCmdPool->close();
    bool didSubmit = fMainCmdBuffer->submitToQueue(
            this, fQueue, fSemaphoresToSignal, fSemaphoresToWaitOn, submitInfo);

    bool syncSucceeded = true;
    if (didSubmit && submitInfo.fSync == GrSyncCpu::kYes) {
        syncSucceeded = fMainCmdBuffer->forceSync(this);
    }

    fDrawables.clear();

    if (didSubmit) {
        for (int i = 0; i < fSemaphoresToWaitOn.size(); ++i) {
            fSemaphoresToWaitOn[i]->unref();
        }
        fSemaphoresToWaitOn.clear();
    }

    for (int i = 0; i < fSemaphoresToSignal.size(); ++i) {
        fSemaphoresToSignal[i]->unref();
    }
    fSemaphoresToSignal.clear();

    fMainCmdBuffer = nullptr;
    fMainCmdPool.reset();
    fMainCmdPool.reset(fResourceProvider.findOrCreateCommandPool());
    if (fMainCmdPool) {
        fMainCmdBuffer = fMainCmdPool->getPrimaryCommandBuffer();
        SkASSERT(fMainCmdBuffer);
        fMainCmdBuffer->begin(this);
    }
    fResourceProvider.checkCommandBuffers();
    return didSubmit && syncSucceeded;
}

sk_sp<GrGpuBuffer> GrVkGpu::onCreateBuffer(size_t size,
                                           GrGpuBufferType type,
                                           GrAccessPattern accessPattern) {
    SkASSERT(skia_rs_ganesh_vk_gpu_validate_buffer_access(
            static_cast<uint32_t>(type), static_cast<uint32_t>(accessPattern)));
    return GrVkBuffer::Make(this, size, type, accessPattern);
}

bool GrVkGpu::onWritePixels(GrSurface* surface,
                            SkIRect rect,
                            GrColorType surfaceColorType,
                            GrColorType srcColorType,
                            const GrMipLevel texels[],
                            int mipLevelCount,
                            bool prepForTexSampling) {
    GrVkTexture* texture = static_cast<GrVkTexture*>(surface->asTexture());
    if (!texture) {
        return false;
    }
    GrVkImage* texImage = texture->textureImage();

    if (!mipLevelCount || !texels[0].fPixels) {
        return false;
    }

    SkASSERT(!skgpu::VkFormatIsCompressed(texImage->imageFormat()));
    bool success = false;
    bool linearTiling = texImage->isLinearTiled();
    if (linearTiling) {
        if (mipLevelCount > 1) {
            SkDebugf("Can't upload mipmap data to linear tiled texture");
            return false;
        }
        if (VK_IMAGE_LAYOUT_PREINITIALIZED != texImage->currentLayout()) {
            texImage->setImageLayout(this,
                                     VK_IMAGE_LAYOUT_GENERAL,
                                     VK_ACCESS_HOST_WRITE_BIT,
                                     VK_PIPELINE_STAGE_HOST_BIT,
                                     false);
            GrSubmitInfo submitInfo;
            submitInfo.fSync = GrSyncCpu::kYes;
            if (!this->submitCommandBuffer(submitInfo)) {
                return false;
            }
        }
        success = this->uploadTexDataLinear(
                texImage, rect, srcColorType, texels[0].fPixels, texels[0].fRowBytes);
    } else {
        SkASSERT(mipLevelCount <= (int)texImage->mipLevels());
        success = this->uploadTexDataOptimal(texImage, rect, srcColorType, texels, mipLevelCount);
        if (1 == mipLevelCount) {
            texture->markMipmapsDirty();
        }
    }

    if (prepForTexSampling) {
        texImage->setImageLayout(this,
                                 VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                 VK_ACCESS_SHADER_READ_BIT,
                                 VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                                 false);
    }

    return success;
}

static void add_transfer_dst_buffer_mem_barrier(
        GrVkGpu* gpu, GrVkBuffer* dst, size_t offset, size_t size, bool after) {
    FfiBufferTransferBarrierPlan plan = skia_rs_ganesh_vk_gpu_plan_buffer_transfer_barrier(
            static_cast<uint32_t>(dst->intendedType()), after);
    if (!plan.needed) {
        return;
    }

    VkBufferMemoryBarrier bufferMemoryBarrier = {
            VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER,
            nullptr,
            plan.src_access_mask,
            plan.dst_access_mask,
            VK_QUEUE_FAMILY_IGNORED,
            VK_QUEUE_FAMILY_IGNORED,
            dst->vkBuffer(),
            offset,
            size,
    };

    gpu->addBufferMemoryBarrier(
            plan.src_stage_flags, plan.dst_stage_flags, /*byRegion=*/false, &bufferMemoryBarrier);
}

bool GrVkGpu::onTransferFromBufferToBuffer(sk_sp<GrGpuBuffer> src,
                                           size_t srcOffset,
                                           sk_sp<GrGpuBuffer> dst,
                                           size_t dstOffset,
                                           size_t size) {
    if (!this->currentCommandBuffer()) {
        return false;
    }

    VkBufferCopy copyRegion;
    copyRegion.srcOffset = srcOffset;
    copyRegion.dstOffset = dstOffset;
    copyRegion.size = size;

    add_transfer_dst_buffer_mem_barrier(
            this, static_cast<GrVkBuffer*>(dst.get()), dstOffset, size, /*after=*/false);
    this->currentCommandBuffer()->copyBuffer(this, std::move(src), dst, 1, &copyRegion);
    add_transfer_dst_buffer_mem_barrier(
            this, static_cast<GrVkBuffer*>(dst.get()), dstOffset, size, /*after=*/true);

    return true;
}

bool GrVkGpu::onTransferPixelsTo(GrTexture* texture,
                                 SkIRect rect,
                                 GrColorType surfaceColorType,
                                 GrColorType bufferColorType,
                                 sk_sp<GrGpuBuffer> transferBuffer,
                                 size_t bufferOffset,
                                 size_t rowBytes) {
    if (!this->currentCommandBuffer()) {
        return false;
    }

    size_t bpp = GrColorTypeBytesPerPixel(bufferColorType);
    size_t backendBpp = GrBackendFormatBytesPerPixel(texture->backendFormat());
    FfiBufferImageCopyPlan copyPlan = skia_rs_ganesh_vk_gpu_plan_transfer_pixels_to(
            bpp,
            backendBpp,
            this->vkCaps().transferBufferRowBytesAlignment(),
            bufferOffset,
            rowBytes,
            to_ffi_irect(rect));
    if (!copyPlan.valid) {
        return false;
    }

    GrVkTexture* tex = static_cast<GrVkTexture*>(texture);
    if (!tex) {
        return false;
    }
    GrVkImage* vkImage = tex->textureImage();
    VkFormat format = vkImage->imageFormat();
    SkASSERT(!skgpu::VkFormatIsCompressed(format));

    if (!transferBuffer) {
        return false;
    }

    if (bufferColorType != this->vkCaps().transferColorType(format, surfaceColorType)) {
        return false;
    }
    SkASSERT(skgpu::VkFormatBytesPerBlock(format) == GrColorTypeBytesPerPixel(bufferColorType));
    SkASSERT(SkIRect::MakeSize(texture->dimensions()).contains(rect));

    VkBufferImageCopy region;
    memset(&region, 0, sizeof(VkBufferImageCopy));
    region.bufferOffset = copyPlan.buffer_offset;
    region.bufferRowLength = copyPlan.buffer_row_length;
    region.bufferImageHeight = copyPlan.buffer_image_height;
    region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.imageOffset = {copyPlan.image_offset_x, copyPlan.image_offset_y, 0};
    region.imageExtent = {copyPlan.image_extent_w, copyPlan.image_extent_h, 1};

    vkImage->setImageLayout(this,
                            VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                            VK_ACCESS_TRANSFER_WRITE_BIT,
                            VK_PIPELINE_STAGE_TRANSFER_BIT,
                            false);

    const GrVkBuffer* vkBuffer = static_cast<GrVkBuffer*>(transferBuffer.get());
    this->currentCommandBuffer()->copyBufferToImage(this,
                                                    vkBuffer->vkBuffer(),
                                                    vkImage,
                                                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                                    1,
                                                    &region);
    this->currentCommandBuffer()->addGrBuffer(std::move(transferBuffer));

    tex->markMipmapsDirty();
    return true;
}

bool GrVkGpu::onTransferPixelsFrom(GrSurface* surface,
                                   SkIRect rect,
                                   GrColorType surfaceColorType,
                                   GrColorType bufferColorType,
                                   sk_sp<GrGpuBuffer> transferBuffer,
                                   size_t offset) {
    if (!this->currentCommandBuffer()) {
        return false;
    }
    SkASSERT(surface);
    SkASSERT(transferBuffer);
    if (fProtectedContext == GrProtected::kYes) {
        return false;
    }

    GrVkImage* srcImage;
    if (GrVkRenderTarget* rt = static_cast<GrVkRenderTarget*>(surface->asRenderTarget())) {
        if (rt->wrapsSecondaryCommandBuffer()) {
            return false;
        }
        if (!rt->nonMSAAAttachment()) {
            return false;
        }
        srcImage = rt->nonMSAAAttachment();
    } else {
        SkASSERT(surface->asTexture());
        srcImage = static_cast<GrVkTexture*>(surface->asTexture())->textureImage();
    }

    VkFormat format = srcImage->imageFormat();
    if (bufferColorType != this->vkCaps().transferColorType(format, surfaceColorType)) {
        return false;
    }
    SkASSERT(skgpu::VkFormatBytesPerBlock(format) == GrColorTypeBytesPerPixel(bufferColorType));

    size_t bpp = GrColorTypeBytesPerPixel(bufferColorType);
    SkASSERT(bpp > 0);
    FfiBufferImageCopyPlan copyPlan = skia_rs_ganesh_vk_gpu_plan_transfer_pixels_from(
            bpp, this->vkCaps().transferBufferRowBytesAlignment(), offset, to_ffi_irect(rect));
    if (!copyPlan.valid) {
        return false;
    }

    VkBufferImageCopy region;
    memset(&region, 0, sizeof(VkBufferImageCopy));
    region.bufferOffset = copyPlan.buffer_offset;
    region.bufferRowLength = copyPlan.buffer_row_length;
    region.bufferImageHeight = copyPlan.buffer_image_height;
    region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.imageOffset = {copyPlan.image_offset_x, copyPlan.image_offset_y, 0};
    region.imageExtent = {copyPlan.image_extent_w, copyPlan.image_extent_h, 1};

    srcImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                             VK_ACCESS_TRANSFER_READ_BIT,
                             VK_PIPELINE_STAGE_TRANSFER_BIT,
                             false);

    this->currentCommandBuffer()->copyImageToBuffer(
            this, srcImage, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, transferBuffer, 1, &region);

    GrVkBuffer* vkBuffer = static_cast<GrVkBuffer*>(transferBuffer.get());
    vkBuffer->addMemoryBarrier(VK_ACCESS_TRANSFER_WRITE_BIT,
                               VK_ACCESS_HOST_READ_BIT,
                               VK_PIPELINE_STAGE_TRANSFER_BIT,
                               VK_PIPELINE_STAGE_HOST_BIT,
                               false);
    return true;
}

void GrVkGpu::resolveImage(GrSurface* dst,
                           GrVkRenderTarget* src,
                           const SkIRect& srcRect,
                           const SkIPoint& dstPoint) {
    if (!this->currentCommandBuffer()) {
        return;
    }

    SkASSERT(dst);
    SkASSERT(src && src->colorAttachment() && src->colorAttachment()->numSamples() > 1);

    VkImageResolve resolveInfo;
    resolveInfo.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    resolveInfo.srcOffset = {srcRect.fLeft, srcRect.fTop, 0};
    resolveInfo.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    resolveInfo.dstOffset = {dstPoint.fX, dstPoint.fY, 0};
    resolveInfo.extent = {(uint32_t)srcRect.width(), (uint32_t)srcRect.height(), 1};

    GrVkImage* dstImage;
    GrRenderTarget* dstRT = dst->asRenderTarget();
    GrTexture* dstTex = dst->asTexture();
    if (dstTex) {
        dstImage = static_cast<GrVkTexture*>(dstTex)->textureImage();
    } else {
        SkASSERT(dst->asRenderTarget());
        dstImage = static_cast<GrVkRenderTarget*>(dstRT)->nonMSAAAttachment();
    }
    SkASSERT(dstImage);

    dstImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                             VK_ACCESS_TRANSFER_WRITE_BIT,
                             VK_PIPELINE_STAGE_TRANSFER_BIT,
                             false);

    src->colorAttachment()->setImageLayout(this,
                                           VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                           VK_ACCESS_TRANSFER_READ_BIT,
                                           VK_PIPELINE_STAGE_TRANSFER_BIT,
                                           false);
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(src->colorAttachment()));
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(dst));
    this->currentCommandBuffer()->resolveImage(
            this, *src->colorAttachment(), *dstImage, 1, &resolveInfo);
}

void GrVkGpu::onResolveRenderTarget(GrRenderTarget* target, const SkIRect& resolveRect) {
    SkASSERT(target->numSamples() > 1);
    GrVkRenderTarget* rt = static_cast<GrVkRenderTarget*>(target);
    SkASSERT(rt->colorAttachmentView() && rt->resolveAttachmentView());

    if (this->vkCaps().renderTargetSupportsDiscardableMSAA(rt)) {
        return;
    }

    this->resolveImage(target, rt, resolveRect, SkIPoint::Make(resolveRect.x(), resolveRect.y()));
}

bool GrVkGpu::uploadTexDataLinear(GrVkImage* texImage,
                                  SkIRect rect,
                                  GrColorType dataColorType,
                                  const void* data,
                                  size_t rowBytes) {
    SkASSERT(data);
    SkASSERT(texImage->isLinearTiled());
    SkASSERT(SkIRect::MakeSize(texImage->dimensions()).contains(rect));

    size_t bpp = GrColorTypeBytesPerPixel(dataColorType);

    SkASSERT(VK_IMAGE_LAYOUT_PREINITIALIZED == texImage->currentLayout() ||
             VK_IMAGE_LAYOUT_GENERAL == texImage->currentLayout());
    const VkImageSubresource subres = {
            VK_IMAGE_ASPECT_COLOR_BIT,
            0,
            0,
    };
    VkSubresourceLayout layout;

    const skgpu::VulkanInterface* interface = this->vkInterface();
    GR_VK_CALL(interface, GetImageSubresourceLayout(fDevice, texImage->image(), &subres, &layout));

    const skgpu::VulkanAlloc& alloc = texImage->alloc();
    if (VK_NULL_HANDLE == alloc.fMemory) {
        return false;
    }
    FfiLinearUploadPlan plan =
            skia_rs_ganesh_vk_gpu_plan_linear_upload(bpp, layout.rowPitch, to_ffi_irect(rect));
    SkASSERT(plan.size + plan.offset <= alloc.fSize);

    auto checkResult = [this](VkResult result) { return this->checkVkResult(result); };
    auto allocator = this->memoryAllocator();
    void* mapPtr = skgpu::VulkanMemory::MapAlloc(allocator, alloc, checkResult);
    if (!mapPtr) {
        return false;
    }
    mapPtr = reinterpret_cast<char*>(mapPtr) + plan.offset;

    SkRectMemcpy(mapPtr,
                 static_cast<size_t>(layout.rowPitch),
                 data,
                 rowBytes,
                 plan.trim_row_bytes,
                 rect.height());

    skgpu::VulkanMemory::FlushMappedAlloc(allocator, alloc, plan.offset, plan.size, checkResult);
    skgpu::VulkanMemory::UnmapAlloc(allocator, alloc);

    return true;
}

static size_t fill_in_compressed_regions(const GrVkCaps& vkCaps,
                                         GrStagingBufferManager* stagingBufferManager,
                                         TArray<VkBufferImageCopy>* regions,
                                         TArray<size_t>* individualMipOffsets,
                                         GrStagingBufferManager::Slice* slice,
                                         SkTextureCompressionType compression,
                                         VkFormat vkFormat,
                                         SkISize dimensions,
                                         skgpu::Mipmapped mipmapped) {
    SkASSERT(compression != SkTextureCompressionType::kNone);
    int numMipLevels = skia_rs_ganesh_vk_gpu_compute_total_mip_levels(
            dimensions.width(), dimensions.height(), mipmapped == skgpu::Mipmapped::kYes);

    regions->reserve_exact(regions->size() + numMipLevels);
    individualMipOffsets->reserve_exact(individualMipOffsets->size() + numMipLevels);

    size_t bytesPerBlock = skgpu::VkFormatBytesPerBlock(vkFormat);
    size_t bufferSize = SkCompressedDataSize(
            compression, dimensions, individualMipOffsets, mipmapped == skgpu::Mipmapped::kYes);
    SkASSERT(individualMipOffsets->size() == numMipLevels);

    size_t alignment = skia_rs_ganesh_vk_gpu_checked_lcm(
            bytesPerBlock, vkCaps.transferBufferRowBytesAlignment());
    if (alignment == 0) {
        return 0;
    }
    *slice = stagingBufferManager->allocateStagingBufferSlice(bufferSize, alignment);
    if (!slice->fBuffer) {
        return 0;
    }

    for (int i = 0; i < numMipLevels; ++i) {
        VkBufferImageCopy& region = regions->push_back();
        memset(&region, 0, sizeof(VkBufferImageCopy));
        region.bufferOffset = slice->fOffset + (*individualMipOffsets)[i];
        SkISize revisedDimensions = skgpu::CompressedDimensions(compression, dimensions);
        region.bufferRowLength = revisedDimensions.width();
        region.bufferImageHeight = revisedDimensions.height();
        region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, SkToU32(i), 0, 1};
        region.imageOffset = {0, 0, 0};
        region.imageExtent = {SkToU32(dimensions.width()), SkToU32(dimensions.height()), 1};

        dimensions = {std::max(1, dimensions.width() / 2), std::max(1, dimensions.height() / 2)};
    }

    return bufferSize;
}

bool GrVkGpu::uploadTexDataOptimal(GrVkImage* texImage,
                                   SkIRect rect,
                                   GrColorType dataColorType,
                                   const GrMipLevel texels[],
                                   int mipLevelCount) {
    if (!this->currentCommandBuffer()) {
        return false;
    }

    SkASSERT(!texImage->isLinearTiled());
    SkASSERT(mipLevelCount == 1 || rect == SkIRect::MakeSize(texImage->dimensions()));
    SkASSERT(mipLevelCount == 1 || mipLevelCount == (int)texImage->mipLevels());
    SkASSERT(!rect.isEmpty());
    SkASSERT(this->vkCaps().surfaceSupportsWritePixels(texImage));
    SkASSERT(this->vkCaps().isVkFormatTexturable(texImage->imageFormat()));
    size_t bpp = GrColorTypeBytesPerPixel(dataColorType);

    AutoTArray<GrMipLevel> texelsShallowCopy(mipLevelCount);
    std::copy_n(texels, mipLevelCount, texelsShallowCopy.get());

    SkASSERT(bpp > 0);
    size_t rowAlignment = skia_rs_ganesh_vk_gpu_checked_lcm(
            bpp, this->vkCaps().transferBufferRowBytesAlignment());
    if (rowAlignment == 0) {
        return false;
    }

    if (mipLevelCount == 1) {
        SkASSERT(texelsShallowCopy[0].fPixels && texelsShallowCopy[0].fRowBytes);
    }

    TArray<size_t> individualMipOffsets;
    size_t combinedBufferSize = GrComputeCombinedBufferSize(
            bpp, rect.size(), &individualMipOffsets, mipLevelCount, rowAlignment);
    if (combinedBufferSize == 0) {
        return false;
    }

    GrStagingBufferManager::Slice slice =
            fStagingBufferManager.allocateStagingBufferSlice(combinedBufferSize, rowAlignment);
    if (!slice.fBuffer) {
        return false;
    }

    int uploadLeft = rect.left();
    int uploadTop = rect.top();

    char* buffer = (char*)slice.fOffsetMapPtr;
    TArray<VkBufferImageCopy> regions(mipLevelCount);

    int currentWidth = rect.width();
    int currentHeight = rect.height();
    for (int currentMipLevel = 0; currentMipLevel < mipLevelCount; currentMipLevel++) {
        if (texelsShallowCopy[currentMipLevel].fPixels) {
            FfiOptimalUploadMipPlan mipPlan = skia_rs_ganesh_vk_gpu_plan_optimal_upload_mip(
                    bpp,
                    rowAlignment,
                    currentWidth,
                    currentHeight,
                    slice.fOffset,
                    individualMipOffsets[currentMipLevel]);
            if (!mipPlan.valid) {
                return false;
            }

            const size_t rowBytes = texelsShallowCopy[currentMipLevel].fRowBytes;
            char* dst = buffer + individualMipOffsets[currentMipLevel];
            const char* src = (const char*)texelsShallowCopy[currentMipLevel].fPixels;
            SkRectMemcpy(dst,
                         mipPlan.aligned_row_bytes,
                         src,
                         rowBytes,
                         mipPlan.trim_row_bytes,
                         currentHeight);

            VkBufferImageCopy& region = regions.push_back();
            memset(&region, 0, sizeof(VkBufferImageCopy));
            region.bufferOffset = mipPlan.buffer_offset;
            region.bufferRowLength = mipPlan.buffer_row_length;
            region.bufferImageHeight = mipPlan.buffer_image_height;
            region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, SkToU32(currentMipLevel), 0, 1};
            region.imageOffset = {uploadLeft, uploadTop, 0};
            region.imageExtent = {(uint32_t)currentWidth, (uint32_t)currentHeight, 1};
        }

        currentWidth = std::max(1, currentWidth / 2);
        currentHeight = std::max(1, currentHeight / 2);
    }

    texImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                             VK_ACCESS_TRANSFER_WRITE_BIT,
                             VK_PIPELINE_STAGE_TRANSFER_BIT,
                             false);

    GrVkBuffer* vkBuffer = static_cast<GrVkBuffer*>(slice.fBuffer);
    this->currentCommandBuffer()->copyBufferToImage(this,
                                                    vkBuffer->vkBuffer(),
                                                    texImage,
                                                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                                    regions.size(),
                                                    regions.begin());
    return true;
}

bool GrVkGpu::uploadTexDataCompressed(GrVkImage* uploadTexture,
                                      SkTextureCompressionType compression,
                                      VkFormat vkFormat,
                                      SkISize dimensions,
                                      skgpu::Mipmapped mipmapped,
                                      const void* data,
                                      size_t dataSize) {
    if (!this->currentCommandBuffer()) {
        return false;
    }
    SkASSERT(data);
    SkASSERT(!uploadTexture->isLinearTiled());
    SkASSERT(dimensions.fWidth == uploadTexture->width() &&
             dimensions.fHeight == uploadTexture->height());

    if (dimensions.fWidth == 0 || dimensions.fHeight == 0) {
        return false;
    }

    SkASSERT(uploadTexture->imageFormat() == vkFormat);
    SkASSERT(this->vkCaps().isVkFormatTexturable(vkFormat));

    GrStagingBufferManager::Slice slice;
    TArray<VkBufferImageCopy> regions;
    TArray<size_t> individualMipOffsets;
    SkDEBUGCODE(size_t combinedBufferSize =)
    fill_in_compressed_regions(this->vkCaps(),
                               &fStagingBufferManager,
                               &regions,
                               &individualMipOffsets,
                               &slice,
                               compression,
                               vkFormat,
                               dimensions,
                               mipmapped);
    if (!slice.fBuffer) {
        return false;
    }
    SkASSERT(dataSize == combinedBufferSize);

    {
        char* buffer = (char*)slice.fOffsetMapPtr;
        memcpy(buffer, data, dataSize);
    }

    uploadTexture->setImageLayout(this,
                                  VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                  VK_ACCESS_TRANSFER_WRITE_BIT,
                                  VK_PIPELINE_STAGE_TRANSFER_BIT,
                                  false);

    GrVkBuffer* vkBuffer = static_cast<GrVkBuffer*>(slice.fBuffer);
    this->currentCommandBuffer()->copyBufferToImage(this,
                                                    vkBuffer->vkBuffer(),
                                                    uploadTexture,
                                                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                                    regions.size(),
                                                    regions.begin());

    return true;
}

sk_sp<GrTexture> GrVkGpu::onCreateTexture(SkISize dimensions,
                                          const GrBackendFormat& format,
                                          GrRenderable renderable,
                                          int renderTargetSampleCnt,
                                          skgpu::Budgeted budgeted,
                                          GrProtected isProtected,
                                          int mipLevelCount,
                                          uint32_t levelClearMask,
                                          std::string_view label) {
    VkFormat pixelFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &pixelFormat));
    SkASSERT(!skgpu::VkFormatIsCompressed(pixelFormat));
    SkASSERT(mipLevelCount > 0);

    GrMipmapStatus mipmapStatus =
            mipLevelCount > 1 ? GrMipmapStatus::kDirty : GrMipmapStatus::kNotAllocated;

    sk_sp<GrVkTexture> tex;
    if (renderable == GrRenderable::kYes) {
        tex = GrVkTextureRenderTarget::MakeNewTextureRenderTarget(this,
                                                                  budgeted,
                                                                  dimensions,
                                                                  pixelFormat,
                                                                  mipLevelCount,
                                                                  renderTargetSampleCnt,
                                                                  mipmapStatus,
                                                                  isProtected,
                                                                  label);
    } else {
        tex = GrVkTexture::MakeNewTexture(this,
                                          budgeted,
                                          dimensions,
                                          pixelFormat,
                                          mipLevelCount,
                                          isProtected,
                                          mipmapStatus,
                                          label);
    }

    if (!tex) {
        return nullptr;
    }

    if (levelClearMask) {
        if (!this->currentCommandBuffer()) {
            return nullptr;
        }
        GrVkImage* texImage = tex->textureImage();
        FfiMipLevelRange ffiRanges[32];
        size_t numRanges = skia_rs_ganesh_vk_gpu_compute_level_clear_ranges(
                texImage->mipLevels(), levelClearMask, ffiRanges, 32);
        SkASSERT(numRanges > 0);

        STArray<1, VkImageSubresourceRange> ranges;
        ranges.reserve_exact(static_cast<int>(numRanges));
        for (size_t i = 0; i < numRanges; ++i) {
            auto& range = ranges.push_back();
            range.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
            range.baseArrayLayer = 0;
            range.baseMipLevel = ffiRanges[i].base_mip_level;
            range.layerCount = 1;
            range.levelCount = ffiRanges[i].level_count;
        }
        static constexpr VkClearColorValue kZeroClearColor = {};
        texImage->setImageLayout(this,
                                 VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                 VK_ACCESS_TRANSFER_WRITE_BIT,
                                 VK_PIPELINE_STAGE_TRANSFER_BIT,
                                 false);
        this->currentCommandBuffer()->clearColorImage(
                this, texImage, &kZeroClearColor, ranges.size(), ranges.begin());
    }
    return tex;
}

sk_sp<GrTexture> GrVkGpu::onCreateCompressedTexture(SkISize dimensions,
                                                    const GrBackendFormat& format,
                                                    skgpu::Budgeted budgeted,
                                                    skgpu::Mipmapped mipmapped,
                                                    GrProtected isProtected,
                                                    const void* data,
                                                    size_t dataSize) {
    VkFormat pixelFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &pixelFormat));
    SkASSERT(skgpu::VkFormatIsCompressed(pixelFormat));

    int numMipLevels = skia_rs_ganesh_vk_gpu_compute_total_mip_levels(
            dimensions.width(), dimensions.height(), mipmapped == skgpu::Mipmapped::kYes);

    GrMipmapStatus mipmapStatus = (mipmapped == skgpu::Mipmapped::kYes)
                                          ? GrMipmapStatus::kValid
                                          : GrMipmapStatus::kNotAllocated;

    auto tex = GrVkTexture::MakeNewTexture(this,
                                           budgeted,
                                           dimensions,
                                           pixelFormat,
                                           numMipLevels,
                                           isProtected,
                                           mipmapStatus,
                                           /*label=*/"VkGpu_CreateCompressedTexture");
    if (!tex) {
        return nullptr;
    }

    SkTextureCompressionType compression = GrBackendFormatToCompressionType(format);
    if (!this->uploadTexDataCompressed(
                tex->textureImage(), compression, pixelFormat, dimensions, mipmapped, data, dataSize)) {
        return nullptr;
    }

    return tex;
}

bool GrVkGpu::updateBuffer(sk_sp<GrVkBuffer> buffer,
                           const void* src,
                           VkDeviceSize offset,
                           VkDeviceSize size) {
    if (!this->currentCommandBuffer()) {
        return false;
    }
    add_transfer_dst_buffer_mem_barrier(
            this, static_cast<GrVkBuffer*>(buffer.get()), offset, size, /*after=*/false);
    this->currentCommandBuffer()->updateBuffer(this, buffer, offset, size, src);
    add_transfer_dst_buffer_mem_barrier(
            this, static_cast<GrVkBuffer*>(buffer.get()), offset, size, /*after=*/true);

    return true;
}

bool GrVkGpu::zeroBuffer(sk_sp<GrGpuBuffer> buffer) {
    if (!this->currentCommandBuffer()) {
        return false;
    }

    add_transfer_dst_buffer_mem_barrier(
            this, static_cast<GrVkBuffer*>(buffer.get()), /*offset=*/0, buffer->size(), /*after=*/false);
    this->currentCommandBuffer()->fillBuffer(
            this, buffer, /*offset=*/0, buffer->size(), /*data=*/0);
    add_transfer_dst_buffer_mem_barrier(
            this, static_cast<GrVkBuffer*>(buffer.get()), /*offset=*/0, buffer->size(), /*after=*/true);

    return true;
}

static bool check_image_info(const GrVkCaps& caps,
                             const GrVkImageInfo& info,
                             bool needsAllocation,
                             uint32_t graphicsQueueIndex) {
    return skia_rs_ganesh_vk_gpu_check_image_info(
            VK_NULL_HANDLE != info.fImage,
            VK_NULL_HANDLE != info.fAlloc.fMemory,
            needsAllocation,
            static_cast<uint32_t>(info.fImageLayout),
            caps.supportsSwapchain(),
            info.fCurrentQueueFamily,
            static_cast<uint32_t>(info.fSharingMode),
            graphicsQueueIndex,
            info.fYcbcrConversionInfo.isValid(),
            caps.supportsYcbcrConversion(),
            info.fYcbcrConversionInfo.isValid() && info.fYcbcrConversionInfo.hasExternalFormat(),
            info.fImageUsageFlags);
}

static bool check_tex_image_info(const GrVkCaps& caps, const GrVkImageInfo& info) {
    return skia_rs_ganesh_vk_gpu_check_tex_image_info(
            info.fSampleCount,
            info.fYcbcrConversionInfo.isValid() && info.fYcbcrConversionInfo.hasExternalFormat(),
            static_cast<uint32_t>(info.fImageTiling),
            caps.isVkFormatTexturable(info.fFormat),
            caps.isVkFormatTexturableLinearly(info.fFormat),
            caps.supportsDRMFormatModifiers(),
            info.fImageUsageFlags);
}

static bool check_rt_image_info(const GrVkCaps& caps,
                                const GrVkImageInfo& info,
                                bool resolveOnly) {
    return skia_rs_ganesh_vk_gpu_check_rt_image_info(
            caps.isFormatRenderable(info.fFormat, info.fSampleCount),
            resolveOnly,
            info.fImageUsageFlags);
}

sk_sp<GrTexture> GrVkGpu::onWrapBackendTexture(const GrBackendTexture& backendTex,
                                               GrWrapOwnership ownership,
                                               GrWrapCacheable cacheable,
                                               GrIOType ioType) {
    GrVkImageInfo imageInfo;
    if (!GrBackendTextures::GetVkImageInfo(backendTex, &imageInfo)) {
        return nullptr;
    }

    if (!check_image_info(this->vkCaps(),
                          imageInfo,
                          kAdopt_GrWrapOwnership == ownership,
                          this->queueIndex())) {
        return nullptr;
    }

    if (!check_tex_image_info(this->vkCaps(), imageInfo)) {
        return nullptr;
    }

    if (backendTex.isProtected() && (fProtectedContext == GrProtected::kNo)) {
        return nullptr;
    }

    sk_sp<skgpu::MutableTextureState> mutableState = backendTex.getMutableState();
    SkASSERT(mutableState);
    return GrVkTexture::MakeWrappedTexture(this,
                                           backendTex.dimensions(),
                                           ownership,
                                           cacheable,
                                           ioType,
                                           imageInfo,
                                           std::move(mutableState));
}

sk_sp<GrTexture> GrVkGpu::onWrapCompressedBackendTexture(const GrBackendTexture& beTex,
                                                         GrWrapOwnership ownership,
                                                         GrWrapCacheable cacheable) {
    return this->onWrapBackendTexture(beTex, ownership, cacheable, kRead_GrIOType);
}

sk_sp<GrTexture> GrVkGpu::onWrapRenderableBackendTexture(const GrBackendTexture& backendTex,
                                                         int sampleCnt,
                                                         GrWrapOwnership ownership,
                                                         GrWrapCacheable cacheable) {
    GrVkImageInfo imageInfo;
    if (!GrBackendTextures::GetVkImageInfo(backendTex, &imageInfo)) {
        return nullptr;
    }

    if (!check_image_info(this->vkCaps(),
                          imageInfo,
                          kAdopt_GrWrapOwnership == ownership,
                          this->queueIndex())) {
        return nullptr;
    }

    if (!check_tex_image_info(this->vkCaps(), imageInfo)) {
        return nullptr;
    }
    bool resolveOnly = sampleCnt > 1;
    if (!check_rt_image_info(this->vkCaps(), imageInfo, resolveOnly)) {
        return nullptr;
    }

    if (backendTex.isProtected() && (fProtectedContext == GrProtected::kNo)) {
        return nullptr;
    }

    sampleCnt = this->vkCaps().getRenderTargetSampleCount(sampleCnt, imageInfo.fFormat);

    sk_sp<skgpu::MutableTextureState> mutableState = backendTex.getMutableState();
    SkASSERT(mutableState);

    return GrVkTextureRenderTarget::MakeWrappedTextureRenderTarget(this,
                                                                   backendTex.dimensions(),
                                                                   sampleCnt,
                                                                   ownership,
                                                                   cacheable,
                                                                   imageInfo,
                                                                   std::move(mutableState));
}

sk_sp<GrRenderTarget> GrVkGpu::onWrapBackendRenderTarget(const GrBackendRenderTarget& backendRT) {
    GrVkImageInfo info;
    if (!GrBackendRenderTargets::GetVkImageInfo(backendRT, &info)) {
        return nullptr;
    }

    if (!check_image_info(this->vkCaps(), info, false, this->queueIndex())) {
        return nullptr;
    }

    static bool kResolveOnly = false;
    if (!check_rt_image_info(this->vkCaps(), info, kResolveOnly)) {
        return nullptr;
    }

    if (backendRT.isProtected() && (fProtectedContext == GrProtected::kNo)) {
        return nullptr;
    }

    sk_sp<skgpu::MutableTextureState> mutableState = backendRT.getMutableState();
    SkASSERT(mutableState);

    sk_sp<GrVkRenderTarget> tgt = GrVkRenderTarget::MakeWrappedRenderTarget(
            this, backendRT.dimensions(), backendRT.sampleCnt(), info, std::move(mutableState));

    SkASSERT(!backendRT.stencilBits());
    if (tgt) {
        SkASSERT(tgt->canAttemptStencilAttachment(tgt->numSamples() > 1));
    }

    return tgt;
}

sk_sp<GrRenderTarget> GrVkGpu::onWrapVulkanSecondaryCBAsRenderTarget(
        const SkImageInfo& imageInfo, const GrVkDrawableInfo& vkInfo) {
    int maxSize = this->caps()->maxTextureSize();
    if (imageInfo.width() > maxSize || imageInfo.height() > maxSize) {
        return nullptr;
    }

    GrBackendFormat backendFormat = GrBackendFormats::MakeVk(vkInfo.fFormat);
    if (!backendFormat.isValid()) {
        return nullptr;
    }
    int sampleCnt = this->vkCaps().getRenderTargetSampleCount(1, vkInfo.fFormat);
    if (!sampleCnt) {
        return nullptr;
    }

    return GrVkRenderTarget::MakeSecondaryCBRenderTarget(this, imageInfo.dimensions(), vkInfo);
}

bool GrVkGpu::loadMSAAFromResolve(GrVkCommandBuffer* commandBuffer,
                                  const GrVkRenderPass& renderPass,
                                  GrAttachment* dst,
                                  GrVkImage* src,
                                  const SkIRect& srcRect) {
    return fMSAALoadManager.loadMSAAFromResolve(this, commandBuffer, renderPass, dst, src, srcRect);
}

bool GrVkGpu::onRegenerateMipMapLevels(GrTexture* tex) {
    if (!this->currentCommandBuffer()) {
        return false;
    }
    auto* vkTex = static_cast<GrVkTexture*>(tex)->textureImage();
    if (vkTex->isLinearTiled()) {
        SkDebugf("Trying to create mipmap for linear tiled texture");
        return false;
    }
    SkASSERT(tex->textureType() == GrTextureType::k2D);

    const GrVkCaps& caps = this->vkCaps();
    if (!caps.formatCanBeDstofBlit(vkTex->imageFormat(), false) ||
        !caps.formatCanBeSrcofBlit(vkTex->imageFormat(), false) || !caps.mipmapSupport()) {
        return false;
    }

    uint32_t levelCount = static_cast<uint32_t>(
            skia_rs_ganesh_vk_gpu_compute_total_mip_levels(tex->width(), tex->height(), true));
    SkASSERT(levelCount == vkTex->mipLevels());

    vkTex->setImageLayout(this,
                          VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                          VK_ACCESS_TRANSFER_WRITE_BIT,
                          VK_PIPELINE_STAGE_TRANSFER_BIT,
                          false);

    SkASSERT(GrVkFormatIsSupported(vkTex->imageFormat()));
    VkImageMemoryBarrier imageMemoryBarrier = {
            VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
            nullptr,
            VK_ACCESS_TRANSFER_WRITE_BIT,
            VK_ACCESS_TRANSFER_READ_BIT,
            VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            VK_QUEUE_FAMILY_IGNORED,
            VK_QUEUE_FAMILY_IGNORED,
            vkTex->image(),
            {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1},
    };

    FfiMipmapBlitStep steps[32];
    size_t numSteps = skia_rs_ganesh_vk_gpu_plan_mipmap_steps(
            tex->width(), tex->height(), levelCount, steps, 32);

    VkImageBlit blitRegion;
    memset(&blitRegion, 0, sizeof(VkImageBlit));
    for (size_t i = 0; i < numSteps; ++i) {
        const FfiMipmapBlitStep& s = steps[i];
        imageMemoryBarrier.subresourceRange.baseMipLevel = s.src_mip_level;
        this->addImageMemoryBarrier(vkTex->resource(),
                                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                                    false,
                                    &imageMemoryBarrier);

        blitRegion.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, s.src_mip_level, 0, 1};
        blitRegion.srcOffsets[0] = {0, 0, 0};
        blitRegion.srcOffsets[1] = {s.src_width, s.src_height, 1};
        blitRegion.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, s.dst_mip_level, 0, 1};
        blitRegion.dstOffsets[0] = {0, 0, 0};
        blitRegion.dstOffsets[1] = {s.dst_width, s.dst_height, 1};
        this->currentCommandBuffer()->blitImage(this,
                                                vkTex->resource(),
                                                vkTex->image(),
                                                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                                vkTex->resource(),
                                                vkTex->image(),
                                                VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                                1,
                                                &blitRegion,
                                                VK_FILTER_LINEAR);
    }
    if (levelCount > 1) {
        imageMemoryBarrier.subresourceRange.baseMipLevel = levelCount - 1;
        this->addImageMemoryBarrier(vkTex->resource(),
                                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                                    false,
                                    &imageMemoryBarrier);
        vkTex->updateImageLayout(VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    }
    return true;
}

sk_sp<GrAttachment> GrVkGpu::makeStencilAttachment(const GrBackendFormat& /*colorFormat*/,
                                                   SkISize dimensions,
                                                   int numStencilSamples) {
    VkFormat sFmt = this->vkCaps().preferredStencilFormat();
    fStats.incStencilAttachmentCreates();
    return GrVkImage::MakeStencil(this, dimensions, numStencilSamples, sFmt);
}

sk_sp<GrAttachment> GrVkGpu::makeMSAAAttachment(SkISize dimensions,
                                                const GrBackendFormat& format,
                                                int numSamples,
                                                GrProtected isProtected,
                                                GrMemoryless memoryless) {
    VkFormat pixelFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &pixelFormat));
    SkASSERT(!skgpu::VkFormatIsCompressed(pixelFormat));
    SkASSERT(this->vkCaps().isFormatRenderable(pixelFormat, numSamples));

    fStats.incMSAAAttachmentCreates();
    return GrVkImage::MakeMSAA(this, dimensions, numSamples, pixelFormat, isProtected, memoryless);
}

bool copy_src_data(char* mapPtr,
                   VkFormat vkFormat,
                   const TArray<size_t>& individualMipOffsets,
                   const GrPixmap srcData[],
                   int numMipLevels) {
    SkASSERT(srcData && numMipLevels);
    SkASSERT(!skgpu::VkFormatIsCompressed(vkFormat));
    SkASSERT(individualMipOffsets.size() == numMipLevels);
    SkASSERT(mapPtr);

    size_t bytesPerPixel = skgpu::VkFormatBytesPerBlock(vkFormat);

    for (int level = 0; level < numMipLevels; ++level) {
        const size_t trimRB = srcData[level].info().width() * bytesPerPixel;
        SkRectMemcpy(mapPtr + individualMipOffsets[level],
                     trimRB,
                     srcData[level].addr(),
                     srcData[level].rowBytes(),
                     trimRB,
                     srcData[level].height());
    }
    return true;
}

bool GrVkGpu::createVkImageForBackendSurface(VkFormat vkFormat,
                                             SkISize dimensions,
                                             int sampleCnt,
                                             GrTexturable texturable,
                                             GrRenderable renderable,
                                             skgpu::Mipmapped mipmapped,
                                             GrVkImageInfo* info,
                                             GrProtected isProtected) {
    SkASSERT(texturable == GrTexturable::kYes || renderable == GrRenderable::kYes);

    int resolvedSampleCnt = (renderable == GrRenderable::kYes)
                                    ? fVkCaps->getRenderTargetSampleCount(sampleCnt, vkFormat)
                                    : sampleCnt;
    FfiBackendSurfaceImagePlan plan = skia_rs_ganesh_vk_gpu_plan_backend_surface_image(
            fProtectedContext == GrProtected::kYes,
            isProtected == GrProtected::kYes,
            texturable == GrTexturable::kYes,
            renderable == GrRenderable::kYes,
            fVkCaps->isVkFormatTexturable(vkFormat),
            sampleCnt,
            resolvedSampleCnt,
            dimensions.width(),
            dimensions.height(),
            mipmapped == skgpu::Mipmapped::kYes);
    if (!plan.valid) {
        return false;
    }

    GrVkImage::ImageDesc imageDesc;
    imageDesc.fImageType = VK_IMAGE_TYPE_2D;
    imageDesc.fFormat = vkFormat;
    imageDesc.fWidth = dimensions.width();
    imageDesc.fHeight = dimensions.height();
    imageDesc.fLevels = plan.num_mip_levels;
    imageDesc.fSamples = plan.sample_count;
    imageDesc.fImageTiling = VK_IMAGE_TILING_OPTIMAL;
    imageDesc.fUsageFlags = plan.usage_flags;
    imageDesc.fMemProps = VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT;
    imageDesc.fIsProtected = fProtectedContext;

    if (!GrVkImage::InitImageInfo(this, imageDesc, info)) {
        SkDebugf("Failed to init image info\n");
        return false;
    }

    return true;
}

bool GrVkGpu::onClearBackendTexture(const GrBackendTexture& backendTexture,
                                    sk_sp<skgpu::RefCntedCallback> finishedCallback,
                                    std::array<float, 4> color) {
    GrVkImageInfo info;
    SkAssertResult(GrBackendTextures::GetVkImageInfo(backendTexture, &info));

    sk_sp<skgpu::MutableTextureState> mutableState = backendTexture.getMutableState();
    SkASSERT(mutableState);
    sk_sp<GrVkTexture> texture = GrVkTexture::MakeWrappedTexture(this,
                                                                 backendTexture.dimensions(),
                                                                 kBorrow_GrWrapOwnership,
                                                                 GrWrapCacheable::kNo,
                                                                 kRW_GrIOType,
                                                                 info,
                                                                 std::move(mutableState));
    if (!texture) {
        return false;
    }
    GrVkImage* texImage = texture->textureImage();

    GrVkPrimaryCommandBuffer* cmdBuffer = this->currentCommandBuffer();
    if (!cmdBuffer) {
        return false;
    }

    texImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                             VK_ACCESS_TRANSFER_WRITE_BIT,
                             VK_PIPELINE_STAGE_TRANSFER_BIT,
                             false);

    SkASSERT(!skgpu::VkFormatIsCompressed(info.fFormat));

    VkClearColorValue vkColor;
    vkColor.float32[0] = color[0];
    vkColor.float32[1] = color[1];
    vkColor.float32[2] = color[2];
    vkColor.float32[3] = color[3];
    VkImageSubresourceRange range;
    range.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
    range.baseArrayLayer = 0;
    range.baseMipLevel = 0;
    range.layerCount = 1;
    range.levelCount = info.fLevelCount;
    cmdBuffer->clearColorImage(this, texImage, &vkColor, 1, &range);

    texImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                             VK_ACCESS_SHADER_READ_BIT,
                             VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                             false);

    if (finishedCallback) {
        this->addFinishedCallback(std::move(finishedCallback));
    }
    return true;
}

GrBackendTexture GrVkGpu::onCreateBackendTexture(SkISize dimensions,
                                                 const GrBackendFormat& format,
                                                 GrRenderable renderable,
                                                 skgpu::Mipmapped mipmapped,
                                                 GrProtected isProtected,
                                                 std::string_view label) {
    const GrVkCaps& caps = this->vkCaps();

    if (fProtectedContext != isProtected) {
        return {};
    }

    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(format, &vkFormat)) {
        return {};
    }

    if (!caps.isVkFormatTexturable(vkFormat)) {
        return {};
    }

    if (skgpu::VkFormatNeedsYcbcrSampler(vkFormat)) {
        return {};
    }

    GrVkImageInfo info;
    if (!this->createVkImageForBackendSurface(
                vkFormat, dimensions, 1, GrTexturable::kYes, renderable, mipmapped, &info, isProtected)) {
        return {};
    }

    return GrBackendTextures::MakeVk(dimensions.width(), dimensions.height(), info);
}

GrBackendTexture GrVkGpu::onCreateCompressedBackendTexture(SkISize dimensions,
                                                           const GrBackendFormat& format,
                                                           skgpu::Mipmapped mipmapped,
                                                           GrProtected isProtected) {
    return this->onCreateBackendTexture(dimensions,
                                        format,
                                        GrRenderable::kNo,
                                        mipmapped,
                                        isProtected,
                                        /*label=*/"VkGpu_CreateCompressedBackendTexture");
}

bool GrVkGpu::onUpdateCompressedBackendTexture(const GrBackendTexture& backendTexture,
                                               sk_sp<skgpu::RefCntedCallback> finishedCallback,
                                               const void* data,
                                               size_t size) {
    GrVkImageInfo info;
    SkAssertResult(GrBackendTextures::GetVkImageInfo(backendTexture, &info));

    sk_sp<skgpu::MutableTextureState> mutableState = backendTexture.getMutableState();
    SkASSERT(mutableState);
    sk_sp<GrVkTexture> texture = GrVkTexture::MakeWrappedTexture(this,
                                                                 backendTexture.dimensions(),
                                                                 kBorrow_GrWrapOwnership,
                                                                 GrWrapCacheable::kNo,
                                                                 kRW_GrIOType,
                                                                 info,
                                                                 std::move(mutableState));
    if (!texture) {
        return false;
    }

    GrVkPrimaryCommandBuffer* cmdBuffer = this->currentCommandBuffer();
    if (!cmdBuffer) {
        return false;
    }
    GrVkImage* image = texture->textureImage();
    image->setImageLayout(this,
                          VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                          VK_ACCESS_TRANSFER_WRITE_BIT,
                          VK_PIPELINE_STAGE_TRANSFER_BIT,
                          false);

    SkTextureCompressionType compression =
            GrBackendFormatToCompressionType(backendTexture.getBackendFormat());

    TArray<VkBufferImageCopy> regions;
    TArray<size_t> individualMipOffsets;
    GrStagingBufferManager::Slice slice;

    fill_in_compressed_regions(this->vkCaps(),
                               &fStagingBufferManager,
                               &regions,
                               &individualMipOffsets,
                               &slice,
                               compression,
                               info.fFormat,
                               backendTexture.dimensions(),
                               backendTexture.fMipmapped);

    if (!slice.fBuffer) {
        return false;
    }

    memcpy(slice.fOffsetMapPtr, data, size);

    cmdBuffer->addGrSurface(texture);
    cmdBuffer->copyBufferToImage(this,
                                 static_cast<GrVkBuffer*>(slice.fBuffer)->vkBuffer(),
                                 image,
                                 image->currentLayout(),
                                 regions.size(),
                                 regions.begin());

    image->setImageLayout(this,
                          VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                          VK_ACCESS_SHADER_READ_BIT,
                          VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                          false);

    if (finishedCallback) {
        this->addFinishedCallback(std::move(finishedCallback));
    }
    return true;
}

void set_layout_and_queue_from_mutable_state(GrVkGpu* gpu,
                                             GrVkImage* image,
                                             VkImageLayout newLayout,
                                             uint32_t newQueueFamilyIndex) {
    FfiMutableStateTransitionPlan plan = skia_rs_ganesh_vk_gpu_plan_mutable_state_transition(
            static_cast<uint32_t>(image->currentLayout()),
            image->currentQueueFamilyIndex(),
            static_cast<uint32_t>(newLayout),
            newQueueFamilyIndex);
    if (!plan.should_apply) {
        return;
    }
    VkImageLayout resolvedLayout = static_cast<VkImageLayout>(plan.resolved_layout);
    VkPipelineStageFlags dstStage = GrVkImage::LayoutToPipelineSrcStageFlags(resolvedLayout);
    VkAccessFlags dstAccess = GrVkImage::LayoutToSrcAccessMask(resolvedLayout);

    image->setImageLayoutAndQueueIndex(
            gpu, resolvedLayout, dstAccess, dstStage, false, plan.resolved_queue_family);
}

bool GrVkGpu::setBackendSurfaceState(GrVkImageInfo info,
                                     sk_sp<skgpu::MutableTextureState> currentState,
                                     SkISize dimensions,
                                     VkImageLayout newLayout,
                                     uint32_t newQueueFamilyIndex,
                                     skgpu::MutableTextureState* previousState,
                                     sk_sp<skgpu::RefCntedCallback> finishedCallback) {
    sk_sp<GrVkImage> texture = GrVkImage::MakeWrapped(this,
                                                      dimensions,
                                                      info,
                                                      std::move(currentState),
                                                      GrVkImage::UsageFlags::kColorAttachment,
                                                      kBorrow_GrWrapOwnership,
                                                      GrWrapCacheable::kNo,
                                                      "VkGpu_SetBackendSurfaceState",
                                                      /*forSecondaryCB=*/false);
    SkASSERT(texture);
    if (!texture) {
        return false;
    }
    if (previousState) {
        previousState->set(*texture->getMutableState());
    }
    set_layout_and_queue_from_mutable_state(this, texture.get(), newLayout, newQueueFamilyIndex);
    if (finishedCallback) {
        this->addFinishedCallback(std::move(finishedCallback));
    }
    return true;
}

bool GrVkGpu::setBackendTextureState(const GrBackendTexture& backendTeture,
                                     const skgpu::MutableTextureState& newState,
                                     skgpu::MutableTextureState* previousState,
                                     sk_sp<skgpu::RefCntedCallback> finishedCallback) {
    GrVkImageInfo info;
    SkAssertResult(GrBackendTextures::GetVkImageInfo(backendTeture, &info));
    sk_sp<skgpu::MutableTextureState> currentState = backendTeture.getMutableState();
    SkASSERT(currentState);
    SkASSERT(newState.isValid() && newState.backend() == skgpu::BackendApi::kVulkan);
    return this->setBackendSurfaceState(info,
                                        std::move(currentState),
                                        backendTeture.dimensions(),
                                        skgpu::MutableTextureStates::GetVkImageLayout(newState),
                                        skgpu::MutableTextureStates::GetVkQueueFamilyIndex(newState),
                                        previousState,
                                        std::move(finishedCallback));
}

bool GrVkGpu::setBackendRenderTargetState(const GrBackendRenderTarget& backendRenderTarget,
                                          const skgpu::MutableTextureState& newState,
                                          skgpu::MutableTextureState* previousState,
                                          sk_sp<skgpu::RefCntedCallback> finishedCallback) {
    GrVkImageInfo info;
    SkAssertResult(GrBackendRenderTargets::GetVkImageInfo(backendRenderTarget, &info));
    sk_sp<skgpu::MutableTextureState> currentState = backendRenderTarget.getMutableState();
    SkASSERT(currentState);
    SkASSERT(newState.backend() == skgpu::BackendApi::kVulkan);
    return this->setBackendSurfaceState(info,
                                        std::move(currentState),
                                        backendRenderTarget.dimensions(),
                                        skgpu::MutableTextureStates::GetVkImageLayout(newState),
                                        skgpu::MutableTextureStates::GetVkQueueFamilyIndex(newState),
                                        previousState,
                                        std::move(finishedCallback));
}

void GrVkGpu::xferBarrier(GrRenderTarget* rt, GrXferBarrierType barrierType) {
    GrVkRenderTarget* vkRT = static_cast<GrVkRenderTarget*>(rt);
    SkASSERT(barrierType == kBlend_GrXferBarrierType || barrierType == kTexture_GrXferBarrierType);
    FfiXferBarrierPlan plan =
            skia_rs_ganesh_vk_gpu_plan_xfer_barrier(static_cast<uint32_t>(barrierType));

    GrVkImage* image = vkRT->colorAttachment();
    VkImageMemoryBarrier barrier;
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.pNext = nullptr;
    barrier.srcAccessMask = plan.src_access;
    barrier.dstAccessMask = plan.dst_access;
    barrier.oldLayout = image->currentLayout();
    barrier.newLayout = barrier.oldLayout;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image->image();
    barrier.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, image->mipLevels(), 0, 1};
    this->addImageMemoryBarrier(
            image->resource(), plan.src_stage, plan.dst_stage, plan.by_region, &barrier);
}

void GrVkGpu::onDeleteBackendTexture(const GrBackendTexture& tex) {
    SkASSERT(GrBackendApi::kVulkan == tex.fBackend);

    GrVkImageInfo info;
    if (GrBackendTextures::GetVkImageInfo(tex, &info)) {
        GrVkImage::DestroyImageInfo(this, const_cast<GrVkImageInfo*>(&info));
    }
}

bool GrVkGpu::compile(const GrProgramDesc& desc, const GrProgramInfo& programInfo) {
    GrVkRenderPass::AttachmentsDescriptor attachmentsDescriptor;
    GrVkRenderPass::AttachmentFlags attachmentFlags;
    GrVkRenderTarget::ReconstructAttachmentsDescriptor(
            this->vkCaps(), programInfo, &attachmentsDescriptor, &attachmentFlags);

    FfiCompileRenderPassPlan plan = skia_rs_ganesh_vk_gpu_plan_compile_rp(
            static_cast<uint32_t>(programInfo.renderPassBarriers()),
            this->vkCaps().programInfoWillUseDiscardableMSAA(programInfo),
            static_cast<uint32_t>(programInfo.colorLoadOp()));

    sk_sp<const GrVkRenderPass> renderPass(this->resourceProvider().findCompatibleRenderPass(
            &attachmentsDescriptor,
            attachmentFlags,
            static_cast<GrVkRenderPass::SelfDependencyFlags>(plan.self_dep_flags),
            static_cast<GrVkRenderPass::LoadFromResolve>(plan.load_from_resolve)));
    if (!renderPass) {
        return false;
    }

    GrThreadSafePipelineBuilder::Stats::ProgramCacheResult stat;
    auto pipelineState = this->resourceProvider().findOrCreateCompatiblePipelineState(
            desc, programInfo, renderPass->vkRenderPass(), &stat);
    if (!pipelineState) {
        return false;
    }

    return stat != GrThreadSafePipelineBuilder::Stats::ProgramCacheResult::kHit;
}

#if defined(GPU_TEST_UTILS)
bool GrVkGpu::isTestingOnlyBackendTexture(const GrBackendTexture& tex) const {
    SkASSERT(GrBackendApi::kVulkan == tex.fBackend);

    GrVkImageInfo backend;
    if (!GrBackendTextures::GetVkImageInfo(tex, &backend)) {
        return false;
    }

    if (backend.fImage && backend.fAlloc.fMemory) {
        VkMemoryRequirements req;
        memset(&req, 0, sizeof(req));
        GR_VK_CALL(this->vkInterface(), GetImageMemoryRequirements(fDevice, backend.fImage, &req));
        return skia_rs_ganesh_vk_gpu_is_testing_only_tex_size(req.size);
    }

    return false;
}

GrBackendRenderTarget GrVkGpu::createTestingOnlyBackendRenderTarget(SkISize dimensions,
                                                                    GrColorType ct,
                                                                    int sampleCnt,
                                                                    GrProtected isProtected) {
    if (dimensions.width() > this->caps()->maxRenderTargetSize() ||
        dimensions.height() > this->caps()->maxRenderTargetSize()) {
        return {};
    }

    VkFormat vkFormat = this->vkCaps().getFormatFromColorType(ct);

    GrVkImageInfo info;
    if (!this->createVkImageForBackendSurface(vkFormat,
                                              dimensions,
                                              sampleCnt,
                                              GrTexturable::kNo,
                                              GrRenderable::kYes,
                                              skgpu::Mipmapped::kNo,
                                              &info,
                                              isProtected)) {
        return {};
    }
    return GrBackendRenderTargets::MakeVk(dimensions.width(), dimensions.height(), info);
}

void GrVkGpu::deleteTestingOnlyBackendRenderTarget(const GrBackendRenderTarget& rt) {
    SkASSERT(GrBackendApi::kVulkan == rt.fBackend);

    GrVkImageInfo info;
    if (GrBackendRenderTargets::GetVkImageInfo(rt, &info)) {
        GrSubmitInfo submitInfo;
        submitInfo.fSync = GrSyncCpu::kYes;
        SkAssertResult(this->submitCommandBuffer(submitInfo));
        GrVkImage::DestroyImageInfo(this, const_cast<GrVkImageInfo*>(&info));
    }
}
#endif

void GrVkGpu::addBufferMemoryBarrier(const GrManagedResource* resource,
                                     VkPipelineStageFlags srcStageMask,
                                     VkPipelineStageFlags dstStageMask,
                                     bool byRegion,
                                     VkBufferMemoryBarrier* barrier) const {
    if (!this->currentCommandBuffer()) {
        return;
    }
    SkASSERT(resource);
    this->currentCommandBuffer()->pipelineBarrier(this,
                                                  resource,
                                                  srcStageMask,
                                                  dstStageMask,
                                                  byRegion,
                                                  GrVkCommandBuffer::kBufferMemory_BarrierType,
                                                  barrier);
}

void GrVkGpu::addBufferMemoryBarrier(VkPipelineStageFlags srcStageMask,
                                     VkPipelineStageFlags dstStageMask,
                                     bool byRegion,
                                     VkBufferMemoryBarrier* barrier) const {
    if (!this->currentCommandBuffer()) {
        return;
    }
    this->currentCommandBuffer()->pipelineBarrier(this,
                                                  /*resource=*/nullptr,
                                                  srcStageMask,
                                                  dstStageMask,
                                                  byRegion,
                                                  GrVkCommandBuffer::kBufferMemory_BarrierType,
                                                  barrier);
}

void GrVkGpu::addImageMemoryBarrier(const GrManagedResource* resource,
                                    VkPipelineStageFlags srcStageMask,
                                    VkPipelineStageFlags dstStageMask,
                                    bool byRegion,
                                    VkImageMemoryBarrier* barrier) const {
    if (!this->currentCommandBuffer()) {
        return;
    }
    SkASSERT(resource);
    this->currentCommandBuffer()->pipelineBarrier(this,
                                                  resource,
                                                  srcStageMask,
                                                  dstStageMask,
                                                  byRegion,
                                                  GrVkCommandBuffer::kImageMemory_BarrierType,
                                                  barrier);
}

void GrVkGpu::prepareSurfacesForBackendAccessAndStateUpdates(
        SkSpan<GrSurfaceProxy*> proxies,
        SkSurfaces::BackendSurfaceAccess access,
        const skgpu::MutableTextureState* newState) {
    if (!proxies.empty() && (access == SkSurfaces::BackendSurfaceAccess::kPresent || newState)) {
        SkASSERT(!newState || proxies.size() == 1);
        SkASSERT(!newState || access == SkSurfaces::BackendSurfaceAccess::kNoAccess);
        GrVkImage* image;
        for (GrSurfaceProxy* proxy : proxies) {
            SkASSERT(proxy->isInstantiated());
            if (GrTexture* tex = proxy->peekTexture()) {
                image = static_cast<GrVkTexture*>(tex)->textureImage();
            } else {
                GrRenderTarget* rt = proxy->peekRenderTarget();
                SkASSERT(rt);
                GrVkRenderTarget* vkRT = static_cast<GrVkRenderTarget*>(rt);
                image = vkRT->externalAttachment();
            }
            if (newState) {
                VkImageLayout newLayout = skgpu::MutableTextureStates::GetVkImageLayout(newState);
                uint32_t newIndex = skgpu::MutableTextureStates::GetVkQueueFamilyIndex(newState);
                set_layout_and_queue_from_mutable_state(this, image, newLayout, newIndex);
            } else {
                SkASSERT(access == SkSurfaces::BackendSurfaceAccess::kPresent);
                image->prepareForPresent(this);
            }
        }
    }
}

void GrVkGpu::addFinishedCallback(sk_sp<skgpu::RefCntedCallback> finishedCallback) {
    SkASSERT(finishedCallback);
    fResourceProvider.addFinishedProcToActiveCommandBuffers(std::move(finishedCallback));
}

void GrVkGpu::takeOwnershipOfBuffer(sk_sp<GrGpuBuffer> buffer) {
    this->currentCommandBuffer()->addGrBuffer(std::move(buffer));
}

bool GrVkGpu::onSubmitToGpu(const GrSubmitInfo& info) {
    return this->submitCommandBuffer(info);
}

void GrVkGpu::finishOutstandingGpuWork() {
    VkResult res;
    VK_CALL_RET(res, QueueWaitIdle(fQueue));

    if (this->vkCaps().mustSyncCommandBuffersWithQueue()) {
        fResourceProvider.forceSyncAllCommandBuffers();
    }

    if (skia_rs_ganesh_vk_gpu_should_sleep_after_queue_wait(
                this->vkCaps().sleepAfterLostDeviceWait(),
                static_cast<int32_t>(res),
                this->isDeviceLost())) {
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
}

void GrVkGpu::onReportSubmitHistograms() {
#if SK_HISTOGRAMS_ENABLED
    uint64_t allocatedMemory = 0, usedMemory = 0;
    std::tie(allocatedMemory, usedMemory) = fMemoryAllocator->totalAllocatedAndUsedMemory();
    SkASSERT(usedMemory <= allocatedMemory);
    if (allocatedMemory > 0) {
        SK_HISTOGRAM_PERCENTAGE("VulkanMemoryAllocator.PercentUsed",
                                (usedMemory * 100) / allocatedMemory);
    }
    SK_HISTOGRAM_MEMORY_KB("VulkanMemoryAllocator.AmountAllocated", allocatedMemory >> 10);
#endif
}

void GrVkGpu::copySurfaceAsCopyImage(GrSurface* dst,
                                     GrSurface* src,
                                     GrVkImage* dstImage,
                                     GrVkImage* srcImage,
                                     const SkIRect& srcRect,
                                     const SkIPoint& dstPoint) {
    if (!this->currentCommandBuffer()) {
        return;
    }

#ifdef SK_DEBUG
    int dstSampleCnt = dstImage->numSamples();
    int srcSampleCnt = srcImage->numSamples();
    bool dstHasYcbcr = dstImage->ycbcrConversionInfo().isValid();
    bool srcHasYcbcr = srcImage->ycbcrConversionInfo().isValid();
    VkFormat dstFormat = dstImage->imageFormat();
    VkFormat srcFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(dst->backendFormat(), &srcFormat));
    SkASSERT(this->vkCaps().canCopyImage(
            dstFormat, dstSampleCnt, dstHasYcbcr, srcFormat, srcSampleCnt, srcHasYcbcr));
#endif
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return;
    }

    dstImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                             VK_ACCESS_TRANSFER_WRITE_BIT,
                             VK_PIPELINE_STAGE_TRANSFER_BIT,
                             false);

    srcImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                             VK_ACCESS_TRANSFER_READ_BIT,
                             VK_PIPELINE_STAGE_TRANSFER_BIT,
                             false);

    VkImageCopy copyRegion;
    memset(&copyRegion, 0, sizeof(VkImageCopy));
    copyRegion.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    copyRegion.srcOffset = {srcRect.fLeft, srcRect.fTop, 0};
    copyRegion.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    copyRegion.dstOffset = {dstPoint.fX, dstPoint.fY, 0};
    copyRegion.extent = {(uint32_t)srcRect.width(), (uint32_t)srcRect.height(), 1};

    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(src));
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(dst));
    this->currentCommandBuffer()->copyImage(this,
                                            srcImage,
                                            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                            dstImage,
                                            VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                            1,
                                            &copyRegion);

    SkIRect dstRect =
            SkIRect::MakeXYWH(dstPoint.fX, dstPoint.fY, srcRect.width(), srcRect.height());
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

void GrVkGpu::copySurfaceAsBlit(GrSurface* dst,
                                GrSurface* src,
                                GrVkImage* dstImage,
                                GrVkImage* srcImage,
                                const SkIRect& srcRect,
                                const SkIRect& dstRect,
                                GrSamplerState::Filter filter) {
    if (!this->currentCommandBuffer()) {
        return;
    }

#ifdef SK_DEBUG
    int dstSampleCnt = dstImage->numSamples();
    int srcSampleCnt = srcImage->numSamples();
    bool dstHasYcbcr = dstImage->ycbcrConversionInfo().isValid();
    bool srcHasYcbcr = srcImage->ycbcrConversionInfo().isValid();
    VkFormat dstFormat = dstImage->imageFormat();
    VkFormat srcFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(dst->backendFormat(), &srcFormat));
    SkASSERT(this->vkCaps().canCopyAsBlit(dstFormat,
                                          dstSampleCnt,
                                          dstImage->isLinearTiled(),
                                          dstHasYcbcr,
                                          srcFormat,
                                          srcSampleCnt,
                                          srcImage->isLinearTiled(),
                                          srcHasYcbcr));
#endif
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return;
    }

    dstImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                             VK_ACCESS_TRANSFER_WRITE_BIT,
                             VK_PIPELINE_STAGE_TRANSFER_BIT,
                             false);

    srcImage->setImageLayout(this,
                             VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                             VK_ACCESS_TRANSFER_READ_BIT,
                             VK_PIPELINE_STAGE_TRANSFER_BIT,
                             false);

    VkImageBlit blitRegion;
    memset(&blitRegion, 0, sizeof(VkImageBlit));
    blitRegion.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    blitRegion.srcOffsets[0] = {srcRect.fLeft, srcRect.fTop, 0};
    blitRegion.srcOffsets[1] = {srcRect.fRight, srcRect.fBottom, 1};
    blitRegion.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    blitRegion.dstOffsets[0] = {dstRect.fLeft, dstRect.fTop, 0};
    blitRegion.dstOffsets[1] = {dstRect.fRight, dstRect.fBottom, 1};

    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(src));
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(dst));
    this->currentCommandBuffer()->blitImage(
            this,
            *srcImage,
            *dstImage,
            1,
            &blitRegion,
            filter == GrSamplerState::Filter::kNearest ? VK_FILTER_NEAREST : VK_FILTER_LINEAR);

    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

void GrVkGpu::copySurfaceAsResolve(GrSurface* dst,
                                   GrSurface* src,
                                   const SkIRect& srcRect,
                                   const SkIPoint& dstPoint) {
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return;
    }
    GrVkRenderTarget* srcRT = static_cast<GrVkRenderTarget*>(src->asRenderTarget());
    this->resolveImage(dst, srcRT, srcRect, dstPoint);
    SkIRect dstRect =
            SkIRect::MakeXYWH(dstPoint.fX, dstPoint.fY, srcRect.width(), srcRect.height());
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

bool GrVkGpu::onCopySurface(GrSurface* dst,
                            const SkIRect& dstRect,
                            GrSurface* src,
                            const SkIRect& srcRect,
                            GrSamplerState::Filter filter) {
#ifdef SK_DEBUG
    if (GrVkRenderTarget* srcRT = static_cast<GrVkRenderTarget*>(src->asRenderTarget())) {
        SkASSERT(!srcRT->wrapsSecondaryCommandBuffer());
    }
    if (GrVkRenderTarget* dstRT = static_cast<GrVkRenderTarget*>(dst->asRenderTarget())) {
        SkASSERT(!dstRT->wrapsSecondaryCommandBuffer());
    }
#endif
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return false;
    }

    GrVkImage* dstImage;
    GrVkImage* srcImage;
    GrRenderTarget* dstRT = dst->asRenderTarget();
    if (dstRT) {
        GrVkRenderTarget* vkRT = static_cast<GrVkRenderTarget*>(dstRT);
        if (vkRT->wrapsSecondaryCommandBuffer()) {
            return false;
        }
        if (this->vkCaps().renderTargetSupportsDiscardableMSAA(vkRT)) {
            dstImage = vkRT->resolveAttachment();
        } else {
            dstImage = vkRT->colorAttachment();
        }
    } else if (dst->asTexture()) {
        dstImage = static_cast<GrVkTexture*>(dst->asTexture())->textureImage();
    } else {
        dstImage = static_cast<GrVkImage*>(dst);
    }

    GrRenderTarget* srcRT = src->asRenderTarget();
    if (srcRT) {
        GrVkRenderTarget* vkRT = static_cast<GrVkRenderTarget*>(srcRT);
        if (this->vkCaps().renderTargetSupportsDiscardableMSAA(vkRT)) {
            srcImage = vkRT->resolveAttachment();
        } else {
            srcImage = vkRT->colorAttachment();
        }
    } else if (src->asTexture()) {
        SkASSERT(src->asTexture());
        srcImage = static_cast<GrVkTexture*>(src->asTexture())->textureImage();
    } else {
        srcImage = static_cast<GrVkImage*>(src);
    }

    VkFormat dstFormat = dstImage->imageFormat();
    VkFormat srcFormat = srcImage->imageFormat();

    int dstSampleCnt = dstImage->numSamples();
    int srcSampleCnt = srcImage->numSamples();

    bool dstHasYcbcr = dstImage->ycbcrConversionInfo().isValid();
    bool srcHasYcbcr = srcImage->ycbcrConversionInfo().isValid();

    bool canResolve = this->vkCaps().canCopyAsResolve(
            dstFormat, dstSampleCnt, dstHasYcbcr, srcFormat, srcSampleCnt, srcHasYcbcr);
    bool canCopyImg = this->vkCaps().canCopyImage(
            dstFormat, dstSampleCnt, dstHasYcbcr, srcFormat, srcSampleCnt, srcHasYcbcr);
    bool canBlit = this->vkCaps().canCopyAsBlit(dstFormat,
                                                dstSampleCnt,
                                                dstImage->isLinearTiled(),
                                                dstHasYcbcr,
                                                srcFormat,
                                                srcSampleCnt,
                                                srcImage->isLinearTiled(),
                                                srcHasYcbcr);

    uint32_t strategy = skia_rs_ganesh_vk_gpu_select_copy_strategy(
            to_ffi_irect(srcRect), to_ffi_irect(dstRect), canResolve, canCopyImg, canBlit);
    switch (strategy) {
        case 1:  // Resolve
            this->copySurfaceAsResolve(dst, src, srcRect, dstRect.topLeft());
            return true;
        case 2:  // CopyImage
            this->copySurfaceAsCopyImage(dst, src, dstImage, srcImage, srcRect, dstRect.topLeft());
            return true;
        case 3:  // Blit
            this->copySurfaceAsBlit(dst, src, dstImage, srcImage, srcRect, dstRect, filter);
            return true;
        default:
            return false;
    }
}

bool GrVkGpu::onReadPixels(GrSurface* surface,
                           SkIRect rect,
                           GrColorType surfaceColorType,
                           GrColorType dstColorType,
                           void* buffer,
                           size_t rowBytes) {
    if (surface->isProtected()) {
        return false;
    }

    if (!this->currentCommandBuffer()) {
        return false;
    }

    GrVkImage* image = nullptr;
    GrVkRenderTarget* rt = static_cast<GrVkRenderTarget*>(surface->asRenderTarget());
    if (rt) {
        if (rt->wrapsSecondaryCommandBuffer()) {
            return false;
        }
        image = rt->nonMSAAAttachment();
    } else {
        image = static_cast<GrVkTexture*>(surface->asTexture())->textureImage();
    }

    if (!image) {
        return false;
    }

    if (dstColorType == GrColorType::kUnknown ||
        dstColorType != this->vkCaps().transferColorType(image->imageFormat(), surfaceColorType)) {
        return false;
    }

    image->setImageLayout(this,
                          VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                          VK_ACCESS_TRANSFER_READ_BIT,
                          VK_PIPELINE_STAGE_TRANSFER_BIT,
                          false);

    size_t bpp = GrColorTypeBytesPerPixel(dstColorType);
    FfiReadPixelsPlan plan = skia_rs_ganesh_vk_gpu_plan_read_pixels(
            bpp,
            skgpu::VkFormatBytesPerBlock(image->imageFormat()),
            this->vkCaps().transferBufferRowBytesAlignment(),
            to_ffi_irect(rect));
    if (!plan.valid) {
        return false;
    }

    GrResourceProvider* resourceProvider = this->getContext()->priv().resourceProvider();
    sk_sp<GrGpuBuffer> transferBuffer = resourceProvider->createBuffer(
            plan.total_buffer_size,
            GrGpuBufferType::kXferGpuToCpu,
            kDynamic_GrAccessPattern,
            GrResourceProvider::ZeroInit::kNo);
    if (!transferBuffer) {
        return false;
    }

    GrVkBuffer* vkBuffer = static_cast<GrVkBuffer*>(transferBuffer.get());

    VkBufferImageCopy region;
    memset(&region, 0, sizeof(VkBufferImageCopy));
    region.bufferOffset = 0;
    region.bufferRowLength = plan.buffer_row_length;
    region.bufferImageHeight = 0;
    region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.imageOffset = {plan.image_offset_x, plan.image_offset_y, 0};
    region.imageExtent = {plan.image_extent_w, plan.image_extent_h, 1};

    this->currentCommandBuffer()->copyImageToBuffer(
            this, image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, transferBuffer, 1, &region);

    vkBuffer->addMemoryBarrier(VK_ACCESS_TRANSFER_WRITE_BIT,
                               VK_ACCESS_HOST_READ_BIT,
                               VK_PIPELINE_STAGE_TRANSFER_BIT,
                               VK_PIPELINE_STAGE_HOST_BIT,
                               false);

    GrSubmitInfo submitInfo;
    submitInfo.fSync = GrSyncCpu::kYes;
    if (!this->submitCommandBuffer(submitInfo)) {
        return false;
    }
    void* mappedMemory = transferBuffer->map();
    if (!mappedMemory) {
        return false;
    }

    SkRectMemcpy(buffer,
                 rowBytes,
                 mappedMemory,
                 plan.trans_buffer_row_bytes,
                 plan.tight_row_bytes,
                 rect.height());

    transferBuffer->unmap();
    return true;
}

bool GrVkGpu::beginRenderPass(const GrVkRenderPass* renderPass,
                              sk_sp<const GrVkFramebuffer> framebuffer,
                              const VkClearValue* colorClear,
                              const GrSurface* target,
                              const SkIRect& renderPassBounds,
                              bool forSecondaryCB) {
    if (!this->currentCommandBuffer()) {
        return false;
    }
    SkASSERT(!framebuffer->isExternal());

#ifdef SK_DEBUG
    uint32_t index;
    bool result = renderPass->colorAttachmentIndex(&index);
    SkASSERT(result && 0 == index);
    result = renderPass->stencilAttachmentIndex(&index);
    if (result) {
        SkASSERT(1 == index);
    }
#endif
    VkClearValue clears[3];
    size_t stencilIndex =
            skia_rs_ganesh_vk_gpu_rp_stencil_clear_index(renderPass->hasResolveAttachment());
    clears[0].color = colorClear->color;
    clears[stencilIndex].depthStencil.depth = 0.0f;
    clears[stencilIndex].depthStencil.stencil = 0;

    return this->currentCommandBuffer()->beginRenderPass(
            this, renderPass, std::move(framebuffer), clears, target, renderPassBounds, forSecondaryCB);
}

void GrVkGpu::endRenderPass(GrRenderTarget* target,
                            GrSurfaceOrigin origin,
                            const SkIRect& bounds) {
    SkASSERT(this->currentCommandBuffer());
    this->currentCommandBuffer()->endRenderPass(this);
    this->didWriteToSurface(target, origin, &bounds);
}

bool GrVkGpu::checkVkResult(VkResult result) {
    uint32_t action =
            skia_rs_ganesh_vk_gpu_classify_vk_result(static_cast<int32_t>(result), fDeviceIsLost);
    switch (action) {
        case 0:  // Success
            return true;
        case 1:  // DeviceLostInvokeCallback
        case 2:  // DeviceLostUnknownInvokeCallback
            fDeviceIsLost = true;
            skgpu::InvokeDeviceLostCallback(vkInterface(),
                                            device(),
                                            fDeviceLostContext,
                                            fDeviceLostProc,
                                            vkCaps().supportsDeviceFaultInfo(),
                                            /*isUnknownError=*/action == 2);
            return false;
        case 3:  // DeviceLostAlready
            return false;
        case 4:  // OutOfMemory
            this->setOOMed();
            return false;
        default:
            return false;
    }
}

void GrVkGpu::submitSecondaryCommandBuffer(std::unique_ptr<GrVkSecondaryCommandBuffer> buffer) {
    if (!this->currentCommandBuffer()) {
        return;
    }
    this->currentCommandBuffer()->executeCommands(this, std::move(buffer));
}

void GrVkGpu::submit(GrOpsRenderPass* renderPass) {
    SkASSERT(fCachedOpsRenderPass.get() == renderPass);

    fCachedOpsRenderPass->submit();
    fCachedOpsRenderPass->reset();
}

[[nodiscard]] std::unique_ptr<GrSemaphore> GrVkGpu::makeSemaphore(bool isOwned) {
    return GrVkSemaphore::Make(this, isOwned);
}

std::unique_ptr<GrSemaphore> GrVkGpu::wrapBackendSemaphore(const GrBackendSemaphore& semaphore,
                                                           GrSemaphoreWrapType wrapType,
                                                           GrWrapOwnership ownership) {
    return GrVkSemaphore::MakeWrapped(
            this, GrBackendSemaphores::GetVkSemaphore(semaphore), wrapType, ownership);
}

void GrVkGpu::insertSemaphore(GrSemaphore* semaphore) {
    SkASSERT(semaphore);

    GrVkSemaphore* vkSem = static_cast<GrVkSemaphore*>(semaphore);
    GrVkSemaphore::Resource* resource = vkSem->getResource();
    if (resource->shouldSignal()) {
        resource->ref();
        fSemaphoresToSignal.push_back(resource);
    }
}

void GrVkGpu::waitSemaphore(GrSemaphore* semaphore) {
    SkASSERT(semaphore);

    GrVkSemaphore* vkSem = static_cast<GrVkSemaphore*>(semaphore);
    GrVkSemaphore::Resource* resource = vkSem->getResource();
    if (resource->shouldWait()) {
        resource->ref();
        fSemaphoresToWaitOn.push_back(resource);
    }
}

std::unique_ptr<GrSemaphore> GrVkGpu::prepareTextureForCrossContextUsage(GrTexture* texture) {
    SkASSERT(texture);
    GrVkImage* vkTexture = static_cast<GrVkTexture*>(texture)->textureImage();
    vkTexture->setImageLayout(this,
                              VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                              VK_ACCESS_SHADER_READ_BIT,
                              VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                              false);
    this->submitToGpu();
    return nullptr;
}

void GrVkGpu::addDrawable(std::unique_ptr<SkDrawable::GpuDrawHandler> drawable) {
    fDrawables.emplace_back(std::move(drawable));
}

void GrVkGpu::pipelineCompileWasRequired() {
    fHasNewVkPipelineCacheData = true;
}

bool GrVkGpu::canDetectNewVkPipelineCacheData() const {
    return this->vkCaps().supportsPipelineCreationCacheControl();
}

bool GrVkGpu::hasNewVkPipelineCacheData() const {
    return fHasNewVkPipelineCacheData;
}

void GrVkGpu::storeVkPipelineCacheData(size_t maxSize) {
    if (!this->getContext()->priv().getPersistentCache()) {
        return;
    }

    this->resourceProvider().storePipelineCacheData(maxSize);
    fHasNewVkPipelineCacheData = false;
}
