/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-ganesh-vk-gpu` (ResourceProvider, ContextThreadSafeProxy,
// DirectContext, GrVkGpu) with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/core/SkContext.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/vk/GrVkBackendSemaphore.h"
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "include/gpu/ganesh/vk/GrVkDirectContext.h"
#include "include/gpu/vk/VulkanBackendContext.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/gpu/vk/VulkanMemoryAllocator.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkContextPriv.h"
#include "src/core/SkRectMemcpy.h"
#include "src/core/SkTaskGroup.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/DataUtils.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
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
#include "src/gpu/vk/VulkanMemory.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_core.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_gpu.h"

#include <algorithm>
#include <array>
#include <cstdint>
#include <cstring>
#include <memory>
#include <type_traits>
#include <utility>

using namespace skia_private;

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
bool vk_check_result_cb(void* gpuCtx, int32_t res, const char* opName, bool logOnErr) {
    auto* gpu = static_cast<GrVkGpu*>(gpuCtx);
    VkResult vkRes = static_cast<VkResult>(res);
    if (logOnErr) {
        GR_VK_LOG_IF_NOT_SUCCESS(gpu, vkRes, "%s", opName ? opName : "");
        SkASSERT(VK_SUCCESS == vkRes || VK_ERROR_DEVICE_LOST == vkRes);
    }
    return gpu->checkVkResult(vkRes);
}
#endif

#ifndef SKIA_RS_U_struct_anonymous_VkCtx_84e9ac
#define SKIA_RS_U_struct_anonymous_VkCtx_84e9ac
struct VkCtx {
    SkiaRsVkDeviceCtx c;
    explicit VkCtx(const GrVkGpu* g)
            : c{&g->vkInterface()->fFunctions, g->device(), const_cast<GrVkGpu*>(g), vk_check_result_cb} {}
    operator const SkiaRsVkDeviceCtx*() const { return &c; }
};
#endif

#ifndef SKIA_RS_U_SkiaRsVkIRect_anonymous_to_ffi_irect_const_SkIRe_0c813c
#define SKIA_RS_U_SkiaRsVkIRect_anonymous_to_ffi_irect_const_SkIRe_0c813c
inline SkiaRsVkIRect to_ffi_irect(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif

inline void set_transfer_dst(GrVkGpu* g, GrVkImage* img) {
    img->setImageLayout(g, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_ACCESS_TRANSFER_WRITE_BIT,
                        VK_PIPELINE_STAGE_TRANSFER_BIT, false);
}
inline void set_transfer_src(GrVkGpu* g, GrVkImage* img) {
    img->setImageLayout(g, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_ACCESS_TRANSFER_READ_BIT,
                        VK_PIPELINE_STAGE_TRANSFER_BIT, false);
}
inline void set_shader_read(GrVkGpu* g, GrVkImage* img) {
    img->setImageLayout(g, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_ACCESS_SHADER_READ_BIT,
                        VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, false);
}

inline VkBufferImageCopy make_buf_img_copy(const BufferImageCopyPlan& p) {
    return {p.buffer_offset, p.buffer_row_length, p.buffer_image_height,
            {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, {p.image_offset_x, p.image_offset_y, 0},
            {p.image_extent_w, p.image_extent_h, 1}};
}

inline sk_sp<GrVkTexture> wrap_backend_tex_rw(
        GrVkGpu* gpu, const GrBackendTexture& tex, sk_sp<skgpu::MutableTextureState> mutableState,
        GrVkImageInfo* outInfo) {
    SkAssertResult(GrBackendTextures::GetVkImageInfo(tex, outInfo));
    SkASSERT(mutableState);
    return GrVkTexture::MakeWrappedTexture(gpu, tex.dimensions(), kBorrow_GrWrapOwnership,
                                           GrWrapCacheable::kNo, kRW_GrIOType, *outInfo,
                                           std::move(mutableState));
}

void store_cache_blob_cb(void* ctx, const uint8_t* data, size_t len) {
    auto* gpu = static_cast<GrVkGpu*>(ctx);
    uint32_t key = GrVkGpu::kPipelineCache_PersistentCacheKeyType;
    gpu->getContext()->priv().getPersistentCache()->store(
            *SkData::MakeWithoutCopy(&key, sizeof(uint32_t)),
            *SkData::MakeWithoutCopy(data, len), SkString("VkPipelineCache"));
}

}  // namespace

// ============================================================================
// 1. GrVkResourceProvider (`src/gpu/ganesh/vk/GrVkResourceProvider.cpp`)
// ============================================================================

GrVkResourceProvider::GrVkResourceProvider(GrVkGpu* gpu) : fGpu(gpu), fPipelineCache(VK_NULL_HANDLE) {
    fPipelineStateCache = sk_make_sp<PipelineStateCache>(gpu);
}

GrVkResourceProvider::~GrVkResourceProvider() {
    SkASSERT(fRenderPassArray.empty() && fExternalRenderPasses.empty() &&
             fMSAALoadPipelines.empty() && VK_NULL_HANDLE == fPipelineCache);
}

VkPipelineCache GrVkResourceProvider::pipelineCache() {
    if (fPipelineCache == VK_NULL_HANDLE) {
        TRACE_EVENT0("skia.shaders", "CreatePipelineCache-GrVkResourceProvider");
        sk_sp<SkData> cached;
        if (auto* pc = fGpu->getContext()->priv().getPersistentCache()) {
            uint32_t key = GrVkGpu::kPipelineCache_PersistentCacheKeyType;
            cached = pc->load(*SkData::MakeWithoutCopy(&key, sizeof(uint32_t)));
        }
        const auto& devProps = fGpu->physicalDeviceProperties();
        uint64_t cacheRaw = 0;
        skia_rs_ganesh_vk_gpu_rp_create_pipeline_cache(
                VkCtx(fGpu), cached ? static_cast<const uint8_t*>(cached->data()) : nullptr,
                cached ? cached->size() : 0, devProps.vendorID, devProps.deviceID,
                devProps.pipelineCacheUUID, &cacheRaw);
        fPipelineCache = u64_to_vk<VkPipelineCache>(cacheRaw);
    }
    return fPipelineCache;
}

void GrVkResourceProvider::init() {
    fDescriptorSetManagers.emplace_back(GrVkDescriptorSetManager::CreateUniformManager(fGpu));
    fUniformDSHandle = GrVkDescriptorSetManager::Handle(0);
    fDescriptorSetManagers.emplace_back(GrVkDescriptorSetManager::CreateInputManager(fGpu));
    SkASSERT(2 == fDescriptorSetManagers.size());
    fInputDSHandle = GrVkDescriptorSetManager::Handle(1);
}

sk_sp<const GrVkPipeline> GrVkResourceProvider::makePipeline(
        const GrProgramInfo& programInfo, VkPipelineShaderStageCreateInfo* shaderStageInfo,
        int shaderStageCount, VkRenderPass compatibleRP, VkPipelineLayout layout, uint32_t subpass) {
    return GrVkPipeline::Make(fGpu, programInfo, shaderStageInfo, shaderStageCount,
                              compatibleRP, layout, this->pipelineCache(), subpass);
}

const GrVkRenderPass* GrVkResourceProvider::findCompatibleRenderPass(
        GrVkRenderTarget* target, CompatibleRPHandle* compatibleHandle, bool withResolve,
        bool withStencil, SelfDependencyFlags selfDepFlags, LoadFromResolve loadFromResolve) {
    GrVkRenderPass::AttachmentFlags flags;
    GrVkRenderPass::AttachmentsDescriptor desc;
    if (!target->getAttachmentsDescriptor(&desc, &flags, withResolve, withStencil)) {
        return nullptr;
    }
    return this->findCompatibleRenderPass(&desc, flags, selfDepFlags, loadFromResolve, compatibleHandle);
}

const GrVkRenderPass* GrVkResourceProvider::findCompatibleRenderPass(
        GrVkRenderPass::AttachmentsDescriptor* desc, GrVkRenderPass::AttachmentFlags flags,
        SelfDependencyFlags selfDepFlags, LoadFromResolve loadFromResolve,
        CompatibleRPHandle* compatibleHandle) {
    for (int i = 0; i < fRenderPassArray.size(); ++i) {
        if (fRenderPassArray[i].isCompatible(*desc, flags, selfDepFlags, loadFromResolve)) {
            const GrVkRenderPass* rp = fRenderPassArray[i].getCompatibleRenderPass();
            rp->ref();
            if (compatibleHandle) { *compatibleHandle = CompatibleRPHandle(i); }
            return rp;
        }
    }
    GrVkRenderPass* rp = GrVkRenderPass::CreateSimple(fGpu, desc, flags, selfDepFlags, loadFromResolve);
    if (!rp) { return nullptr; }
    fRenderPassArray.emplace_back(rp);
    if (compatibleHandle) { *compatibleHandle = CompatibleRPHandle(fRenderPassArray.size() - 1); }
    return rp;
}

const GrVkRenderPass* GrVkResourceProvider::findCompatibleExternalRenderPass(
        VkRenderPass renderPass, uint32_t colorAttachmentIndex) {
    for (const GrVkRenderPass* ext : fExternalRenderPasses) {
        if (ext->isCompatibleExternalRP(renderPass)) {
            ext->ref();
            SkDEBUGCODE(uint32_t idx; SkASSERT(ext->colorAttachmentIndex(&idx) && idx == colorAttachmentIndex);)
            return ext;
        }
    }
    const auto* newRP = new GrVkRenderPass(fGpu, renderPass, colorAttachmentIndex);
    fExternalRenderPasses.push_back(newRP);
    newRP->ref();
    return newRP;
}

const GrVkRenderPass* GrVkResourceProvider::findRenderPass(
        GrVkRenderTarget* target, const GrVkRenderPass::LoadStoreOps& colorOps,
        const GrVkRenderPass::LoadStoreOps& resolveOps, const GrVkRenderPass::LoadStoreOps& stencilOps,
        CompatibleRPHandle* compatibleHandle, bool withResolve, bool withStencil,
        SelfDependencyFlags selfDepFlags, LoadFromResolve loadFromResolve) {
    CompatibleRPHandle temp;
    CompatibleRPHandle* p = compatibleHandle ? compatibleHandle : &temp;
    *p = target->compatibleRenderPassHandle(withResolve, withStencil, selfDepFlags, loadFromResolve);
    return p->isValid() ? this->findRenderPass(*p, colorOps, resolveOps, stencilOps) : nullptr;
}

const GrVkRenderPass* GrVkResourceProvider::findRenderPass(
        const CompatibleRPHandle& compatibleHandle, const GrVkRenderPass::LoadStoreOps& colorOps,
        const GrVkRenderPass::LoadStoreOps& resolveOps, const GrVkRenderPass::LoadStoreOps& stencilOps) {
    SkASSERT(compatibleHandle.isValid() && compatibleHandle.toIndex() < fRenderPassArray.size());
    const GrVkRenderPass* rp = fRenderPassArray[compatibleHandle.toIndex()].getRenderPass(
            fGpu, colorOps, resolveOps, stencilOps);
    if (rp) { rp->ref(); }
    return rp;
}

GrVkDescriptorPool* GrVkResourceProvider::findOrCreateCompatibleDescriptorPool(
        VkDescriptorType type, uint32_t count) {
    return GrVkDescriptorPool::Create(fGpu, type, count);
}

GrVkSampler* GrVkResourceProvider::findOrCreateCompatibleSampler(
        GrSamplerState params, const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    GrVkSampler* s = fSamplers.find(GrVkSampler::GenerateKey(params, ycbcrInfo));
    if (!s) {
        s = GrVkSampler::Create(fGpu, params, ycbcrInfo);
        if (!s) { return nullptr; }
        fSamplers.add(s);
    }
    s->ref();
    return s;
}

GrVkSamplerYcbcrConversion* GrVkResourceProvider::findOrCreateCompatibleSamplerYcbcrConversion(
        const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    auto* c = fYcbcrConversions.find(GrVkSamplerYcbcrConversion::GenerateKey(ycbcrInfo));
    if (!c) {
        c = GrVkSamplerYcbcrConversion::Create(fGpu, ycbcrInfo);
        if (!c) { return nullptr; }
        fYcbcrConversions.add(c);
    }
    c->ref();
    return c;
}

GrVkPipelineState* GrVkResourceProvider::findOrCreateCompatiblePipelineState(
        GrRenderTarget* rt, const GrProgramInfo& pi, VkRenderPass compatibleRP,
        bool overrideSubpassForResolveLoad) {
    return fPipelineStateCache->findOrCreatePipelineState(rt, pi, compatibleRP, overrideSubpassForResolveLoad);
}

GrVkPipelineState* GrVkResourceProvider::findOrCreateCompatiblePipelineState(
        const GrProgramDesc& desc, const GrProgramInfo& pi, VkRenderPass compatibleRP,
        GrThreadSafePipelineBuilder::Stats::ProgramCacheResult* stat) {
    auto* tmp = fPipelineStateCache->findOrCreatePipelineState(desc, pi, compatibleRP, stat);
    if (!tmp) { fPipelineStateCache->stats()->incNumPreCompilationFailures(); }
    else { fPipelineStateCache->stats()->incNumPreProgramCacheResult(*stat); }
    return tmp;
}

sk_sp<const GrVkPipeline> GrVkResourceProvider::findOrCreateMSAALoadPipeline(
        const GrVkRenderPass& rp, int numSamples,
        VkPipelineShaderStageCreateInfo* shaderStageInfo, VkPipelineLayout pipelineLayout) {
    for (const auto& entry : fMSAALoadPipelines) {
        if (entry.fRenderPass->isCompatible(rp)) {
            return entry.fPipeline;
        }
    }
    sk_sp<const GrVkPipeline> pipeline = GrVkPipeline::Make(
            fGpu, GrGeometryProcessor::AttributeSet(), GrGeometryProcessor::AttributeSet(),
            GrPrimitiveType::kTriangleStrip, kTopLeft_GrSurfaceOrigin, GrStencilSettings(),
            numSamples, false, skgpu::BlendInfo(), false, false, 0, shaderStageInfo, 2,
            rp.vkRenderPass(), pipelineLayout, /*ownsLayout=*/false, this->pipelineCache());
    if (pipeline) {
        fMSAALoadPipelines.push_back({pipeline, &rp});
    }
    return pipeline;
}

void GrVkResourceProvider::getZeroSamplerDescriptorSetHandle(GrVkDescriptorSetManager::Handle* handle) {
    SkASSERT(handle);
    for (int i = 0; i < fDescriptorSetManagers.size(); ++i) {
        if (fDescriptorSetManagers[i]->isZeroSampler()) {
            *handle = GrVkDescriptorSetManager::Handle(i);
            return;
        }
    }
    fDescriptorSetManagers.emplace_back(GrVkDescriptorSetManager::CreateZeroSamplerManager(fGpu));
    *handle = GrVkDescriptorSetManager::Handle(fDescriptorSetManagers.size() - 1);
}

void GrVkResourceProvider::getSamplerDescriptorSetHandle(
        VkDescriptorType type, const GrVkUniformHandler& uh, GrVkDescriptorSetManager::Handle* handle) {
    SkASSERT(handle && (VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER == type ||
                        VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER == type));
    for (int i = 0; i < fDescriptorSetManagers.size(); ++i) {
        if (fDescriptorSetManagers[i]->isCompatible(type, &uh)) {
            *handle = GrVkDescriptorSetManager::Handle(i);
            return;
        }
    }
    fDescriptorSetManagers.emplace_back(GrVkDescriptorSetManager::CreateSamplerManager(fGpu, type, uh));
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
VkDescriptorSetLayout GrVkResourceProvider::getSamplerDSLayout(const GrVkDescriptorSetManager::Handle& h) const {
    SkASSERT(h.isValid());
    return fDescriptorSetManagers[h.toIndex()]->layout();
}
const GrVkDescriptorSet* GrVkResourceProvider::getUniformDescriptorSet() {
    SkASSERT(fUniformDSHandle.isValid());
    return fDescriptorSetManagers[fUniformDSHandle.toIndex()]->getDescriptorSet(fGpu, fUniformDSHandle);
}
const GrVkDescriptorSet* GrVkResourceProvider::getInputDescriptorSet() {
    SkASSERT(fInputDSHandle.isValid());
    return fDescriptorSetManagers[fInputDSHandle.toIndex()]->getDescriptorSet(fGpu, fInputDSHandle);
}
const GrVkDescriptorSet* GrVkResourceProvider::getSamplerDescriptorSet(const GrVkDescriptorSetManager::Handle& h) {
    SkASSERT(h.isValid());
    return fDescriptorSetManagers[h.toIndex()]->getDescriptorSet(fGpu, h);
}
void GrVkResourceProvider::recycleDescriptorSet(
        const GrVkDescriptorSet* ds, const GrVkDescriptorSetManager::Handle& h) {
    SkASSERT(ds && h.isValid() && h.toIndex() < fDescriptorSetManagers.size());
    fDescriptorSetManagers[h.toIndex()]->recycleDescriptorSet(ds);
}

GrVkCommandPool* GrVkResourceProvider::findOrCreateCommandPool() {
    GrVkCommandPool* result = nullptr;
    if (!fAvailableCommandPools.empty()) {
        result = fAvailableCommandPools.back();
        fAvailableCommandPools.pop_back();
    } else if (!(result = GrVkCommandPool::Create(fGpu))) {
        return nullptr;
    }
    SkASSERT(result->unique());
    SkDEBUGCODE(for (const auto* p : fActiveCommandPools) { SkASSERT(p != result); }
                for (const auto* p : fAvailableCommandPools) { SkASSERT(p != result); })
    fActiveCommandPools.push_back(result);
    result->ref();
    return result;
}

void GrVkResourceProvider::checkCommandBuffers() {
    for (int i = fActiveCommandPools.size() - 1; !fActiveCommandPools.empty() && i >= 0; --i) {
        GrVkCommandPool* pool = fActiveCommandPools[i];
        if (!pool->isOpen() && pool->getPrimaryCommandBuffer()->finished(fGpu)) {
            fActiveCommandPools.removeShuffle(i);
            SkASSERT(pool->unique());
            pool->reset(fGpu);
            if (fGpu->disconnected()) { pool->unref(); return; }
            fAvailableCommandPools.push_back(pool);
        }
    }
}

void GrVkResourceProvider::forceSyncAllCommandBuffers() {
    for (int i = fActiveCommandPools.size() - 1; !fActiveCommandPools.empty() && i >= 0; --i) {
        if (!fActiveCommandPools[i]->isOpen()) {
            fActiveCommandPools[i]->getPrimaryCommandBuffer()->forceSync(fGpu);
        }
    }
}

void GrVkResourceProvider::addFinishedProcToActiveCommandBuffers(sk_sp<skgpu::RefCntedCallback> cb) {
    for (GrVkCommandPool* pool : fActiveCommandPools) {
        pool->getPrimaryCommandBuffer()->addFinishedProc(cb);
    }
}

void GrVkResourceProvider::destroyResources() {
    if (SkTaskGroup* tg = fGpu->getContext()->priv().getTaskGroup()) { tg->wait(); }
    fMSAALoadPipelines.clear();
    for (auto& rpSet : fRenderPassArray) { rpSet.releaseResources(); }
    fRenderPassArray.clear();
    for (const GrVkRenderPass* ext : fExternalRenderPasses) { ext->unref(); }
    fExternalRenderPasses.clear();
    fSamplers.foreach([&](auto* elt) { elt->unref(); });
    fSamplers.reset();
    fYcbcrConversions.foreach([&](auto* elt) { elt->unref(); });
    fYcbcrConversions.reset();
    fPipelineStateCache->release();

    skia_rs_ganesh_vk_core_destroy_handle(
            VkCtx(fGpu), SkiaRsVkDestroyKind_PipelineCache, vk_to_u64(fPipelineCache));
    fPipelineCache = VK_NULL_HANDLE;

    for (GrVkCommandPool* p : fActiveCommandPools) { SkASSERT(p->unique()); p->unref(); }
    fActiveCommandPools.clear();
    this->releaseUnlockedBackendObjects();
    for (auto& mgr : fDescriptorSetManagers) { mgr->release(fGpu); }
    fDescriptorSetManagers.clear();
}

void GrVkResourceProvider::releaseUnlockedBackendObjects() {
    for (GrVkCommandPool* p : fAvailableCommandPools) { SkASSERT(p->unique()); p->unref(); }
    fAvailableCommandPools.clear();
}

void GrVkResourceProvider::storePipelineCacheData(size_t maxSize) {
    VkPipelineCache cache = this->pipelineCache();
    if (cache == VK_NULL_HANDLE) { return; }
    int32_t res = skia_rs_ganesh_vk_gpu_rp_get_pipeline_cache_data(
            VkCtx(fGpu), vk_to_u64(cache), maxSize, store_cache_blob_cb, fGpu);
    if (res != VK_SUCCESS) {
        SkDebugf("%s: vkGetPipelineCacheData: failed vulkan call (%d)", __func__, res);
    }
}

GrVkResourceProvider::CompatibleRenderPassSet::CompatibleRenderPassSet(GrVkRenderPass* rp)
        : fLastReturnedIndex(0) {
    rp->ref();
    fRenderPasses.push_back(rp);
}

bool GrVkResourceProvider::CompatibleRenderPassSet::isCompatible(
        const GrVkRenderPass::AttachmentsDescriptor& desc, GrVkRenderPass::AttachmentFlags flags,
        SelfDependencyFlags selfDepFlags, LoadFromResolve loadFromResolve) const {
    SkASSERT(fRenderPasses[0]);
    return fRenderPasses[0]->isCompatible(desc, flags, selfDepFlags, loadFromResolve);
}

GrVkRenderPass* GrVkResourceProvider::CompatibleRenderPassSet::getRenderPass(
        GrVkGpu* gpu, const GrVkRenderPass::LoadStoreOps& colorOps,
        const GrVkRenderPass::LoadStoreOps& resolveOps, const GrVkRenderPass::LoadStoreOps& stencilOps) {
    for (int i = 0; i < fRenderPasses.size(); ++i) {
        int idx = static_cast<int>(skia_rs_ganesh_vk_gpu_rp_compatible_probe_index(
                static_cast<size_t>(i), static_cast<size_t>(fLastReturnedIndex),
                static_cast<size_t>(fRenderPasses.size())));
        if (fRenderPasses[idx]->equalLoadStoreOps(colorOps, resolveOps, stencilOps)) {
            fLastReturnedIndex = idx;
            return fRenderPasses[idx];
        }
    }
    GrVkRenderPass* rp = GrVkRenderPass::Create(
            gpu, *this->getCompatibleRenderPass(), colorOps, resolveOps, stencilOps);
    if (!rp) { return nullptr; }
    fRenderPasses.push_back(rp);
    fLastReturnedIndex = fRenderPasses.size() - 1;
    return rp;
}

void GrVkResourceProvider::CompatibleRenderPassSet::releaseResources() {
    for (GrVkRenderPass*& rp : fRenderPasses) {
        if (rp) { rp->unref(); rp = nullptr; }
    }
}

// ============================================================================
// 2. GrVkContextThreadSafeProxy & GrVkDirectContext
// ============================================================================

GrVkContextThreadSafeProxy::GrVkContextThreadSafeProxy(const GrContextOptions& opts)
        : GrContextThreadSafeProxy(GrBackendApi::kVulkan, opts) {}

bool GrVkContextThreadSafeProxy::isValidCharacterizationForVulkan(
        sk_sp<const GrCaps> caps, bool isTextureable, skgpu::Mipmapped isMipmapped,
        skgpu::Protected isProtected, bool vkRTSupportsInputAttachment, bool forVulkanSecondaryCB) {
    return skia_rs_ganesh_vk_gpu_is_valid_characterization(
            isTextureable, isMipmapped == skgpu::Mipmapped::kYes,
            isProtected == skgpu::Protected::kYes, vkRTSupportsInputAttachment, forVulkanSecondaryCB,
            static_cast<const GrVkCaps*>(caps.get())->supportsProtectedContent());
}

namespace GrDirectContexts {
sk_sp<GrDirectContext> MakeVulkan(const skgpu::VulkanBackendContext& backendContext) {
    return MakeVulkan(backendContext, GrContextOptions{});
}
sk_sp<GrDirectContext> MakeVulkan(
        const skgpu::VulkanBackendContext& backendContext, const GrContextOptions& options) {
    auto direct = GrDirectContextPriv::Make(
            GrBackendApi::kVulkan, options, sk_make_sp<GrVkContextThreadSafeProxy>(options));
    GrDirectContextPriv::SetGpu(direct, GrVkGpu::Make(backendContext, options, direct.get()));
    return GrDirectContextPriv::Init(direct) ? direct : nullptr;
}
}  // namespace GrDirectContexts

namespace SkContexts {
std::unique_ptr<SkContext> MakeGanesh(
        const skgpu::VulkanBackendContext& vkContext, const SkContextOptions& contextOptions,
        const GrContextOptions& grOptions) {
    auto direct = GrDirectContexts::MakeVulkan(vkContext, grOptions);
    return direct ? SkContextCtorAccessor::MakeContext(
                            contextOptions, std::make_unique<SkGaneshGPUContextAdapter>(std::move(direct)))
                  : nullptr;
}
}  // namespace SkContexts

// ============================================================================
// 3. GrVkGpu (`src/gpu/ganesh/vk/GrVkGpu.cpp`)
// ============================================================================

std::unique_ptr<GrGpu> GrVkGpu::Make(
        const skgpu::VulkanBackendContext& bc, const GrContextOptions& options, GrDirectContext* direct) {
    if (!skia_rs_ganesh_vk_gpu_validate_backend_handles(
                bc.fInstance != VK_NULL_HANDLE, bc.fPhysicalDevice != VK_NULL_HANDLE,
                bc.fDevice != VK_NULL_HANDLE, bc.fQueue != VK_NULL_HANDLE, static_cast<bool>(bc.fGetProc))) {
        return nullptr;
    }
    skgpu::VulkanExtensions defaultExt;
    const auto* extensions = bc.fVkExtensions ? bc.fVkExtensions : &defaultExt;
    uint32_t instVer = 0, physVer = 0;
    auto interface = skgpu::MakeInterface(bc, extensions, &instVer, &physVer);
    if (!interface) { return nullptr; }

    VkPhysicalDeviceFeatures2 localFeatures = {};
    const VkPhysicalDeviceFeatures2* features2 = bc.fDeviceFeatures2;
    if (!features2) {
        if (bc.fDeviceFeatures) { localFeatures.features = *bc.fDeviceFeatures; }
        features2 = &localFeatures;
    }
    sk_sp<GrVkCaps> caps(new GrVkCaps(options, interface.get(), bc.fPhysicalDevice, *features2,
                                      instVer, physVer, *extensions, bc.fProtectedContext));
    if (!caps || !bc.fMemoryAllocator) {
        if (!bc.fMemoryAllocator) {
            SkDEBUGFAIL("No supplied vulkan memory allocator and unable to create one internally.");
        }
        return nullptr;
    }
    std::unique_ptr<GrVkGpu> vkGpu(new GrVkGpu(
            direct, bc, std::move(caps), interface, instVer, physVer, bc.fMemoryAllocator));
    if (!skia_rs_ganesh_vk_gpu_validate_protected_support(
                bc.fProtectedContext == GrProtected::kYes, vkGpu->vkCaps().supportsProtectedContent())) {
        return nullptr;
    }
    return vkGpu;
}

GrVkGpu::GrVkGpu(
        GrDirectContext* direct, const skgpu::VulkanBackendContext& bc, sk_sp<GrVkCaps> caps,
        sk_sp<const skgpu::VulkanInterface> interface, uint32_t /*instVer*/, uint32_t /*physVer*/,
        sk_sp<skgpu::VulkanMemoryAllocator> memoryAllocator)
        : INHERITED(direct), fInterface(std::move(interface)), fMemoryAllocator(std::move(memoryAllocator))
        , fVkCaps(std::move(caps)), fPhysicalDevice(bc.fPhysicalDevice), fDevice(bc.fDevice)
        , fQueue(bc.fQueue), fQueueIndex(bc.fGraphicsQueueIndex), fResourceProvider(this)
        , fStagingBufferManager(this), fDisconnected(false), fHasNewVkPipelineCacheData(false)
        , fProtectedContext(bc.fProtectedContext), fDeviceLostContext(bc.fDeviceLostContext)
        , fDeviceLostProc(bc.fDeviceLostProc) {
    SkASSERT(fMemoryAllocator);
    this->initCaps(fVkCaps);
    skia_rs_ganesh_vk_core_get_phys_dev_props(
            &fInterface->fFunctions, bc.fPhysicalDevice, &fPhysDevProps, &fPhysDevMemProps);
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
    for (auto* s : fSemaphoresToWaitOn) { s->unref(); }
    fSemaphoresToWaitOn.clear();
    for (auto* s : fSemaphoresToSignal) { s->unref(); }
    fSemaphoresToSignal.clear();
    fStagingBufferManager.reset();
    fMSAALoadManager.destroyResources(this);
    fResourceProvider.destroyResources();
}

GrVkGpu::~GrVkGpu() {
    if (!fDisconnected) { this->destroyResources(); }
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

GrThreadSafePipelineBuilder* GrVkGpu::pipelineBuilder() { return fResourceProvider.pipelineStateCache(); }
sk_sp<GrThreadSafePipelineBuilder> GrVkGpu::refPipelineBuilder() { return fResourceProvider.refPipelineStateCache(); }

GrOpsRenderPass* GrVkGpu::onGetOpsRenderPass(
        GrRenderTarget* rt, bool useMSAASurface, GrAttachment* stencil, GrSurfaceOrigin origin,
        const SkIRect& bounds, const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
        const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo,
        const TArray<GrSurfaceProxy*, true>& sampledProxies, GrXferBarrierFlags rpXferBarriers) {
    if (!fCachedOpsRenderPass) {
        fCachedOpsRenderPass = std::make_unique<GrVkOpsRenderPass>(this);
    }
    auto* vkRT = static_cast<GrVkRenderTarget*>(rt);
    SkASSERT(!useMSAASurface || rt->numSamples() > 1 ||
             (this->vkCaps().supportsDiscardableMSAAForDMSAA() && vkRT->resolveAttachment() &&
              vkRT->resolveAttachment()->supportsInputAttachmentUsage()));

    auto plan = skia_rs_ganesh_vk_gpu_plan_ops_rp_setup(
            static_cast<uint32_t>(rpXferBarriers), useMSAASurface,
            this->vkCaps().renderTargetSupportsDiscardableMSAA(vkRT),
            static_cast<uint32_t>(colorInfo.fLoadOp), static_cast<uint32_t>(colorInfo.fStoreOp));

    auto selfDep = static_cast<GrVkRenderPass::SelfDependencyFlags>(plan.self_dep_flags);
    auto loadFromResolve = static_cast<GrVkRenderPass::LoadFromResolve>(plan.load_from_resolve);
    GrOpsRenderPass::LoadAndStoreInfo localColor = colorInfo;
    localColor.fLoadOp = static_cast<GrLoadOp>(plan.local_color_load_op);
    localColor.fStoreOp = static_cast<GrStoreOp>(plan.local_color_store_op);
    GrOpsRenderPass::LoadAndStoreInfo resolveInfo{
            static_cast<GrLoadOp>(plan.resolve_load_op), static_cast<GrStoreOp>(plan.resolve_store_op), {}};

    sk_sp<GrVkFramebuffer> fb =
            vkRT->wrapsSecondaryCommandBuffer()
                    ? vkRT->externalFramebuffer()
                    : sk_ref_sp(vkRT->getFramebuffer(plan.with_resolve, SkToBool(stencil), selfDep, loadFromResolve));
    if (!fb || !fCachedOpsRenderPass->set(rt, std::move(fb), origin, bounds, localColor, stencilInfo,
                                          resolveInfo, selfDep, loadFromResolve, sampledProxies)) {
        return nullptr;
    }
    return fCachedOpsRenderPass.get();
}

bool GrVkGpu::submitCommandBuffer(const GrSubmitInfo& submitInfo) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    if (!this->currentCommandBuffer()) { return false; }
    SkASSERT(!fCachedOpsRenderPass || !fCachedOpsRenderPass->isActive());

    if (skia_rs_ganesh_vk_gpu_should_skip_empty_submit(
                this->currentCommandBuffer()->hasWork(), submitInfo.fSync == GrSyncCpu::kYes,
                static_cast<size_t>(fSemaphoresToSignal.size()), static_cast<size_t>(fSemaphoresToWaitOn.size()))) {
        this->currentCommandBuffer()->callFinishedProcs();
        SkASSERT(fDrawables.empty());
        fResourceProvider.checkCommandBuffers();
        return true;
    }

    fMainCmdBuffer->end(this);
    SkASSERT(fMainCmdPool);
    fMainCmdPool->close();
    bool didSubmit = fMainCmdBuffer->submitToQueue(this, fQueue, fSemaphoresToSignal, fSemaphoresToWaitOn, submitInfo);
    bool syncOk = (!didSubmit || submitInfo.fSync != GrSyncCpu::kYes) || fMainCmdBuffer->forceSync(this);

    fDrawables.clear();
    if (didSubmit) {
        for (auto* s : fSemaphoresToWaitOn) { s->unref(); }
        fSemaphoresToWaitOn.clear();
    }
    for (auto* s : fSemaphoresToSignal) { s->unref(); }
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
    return didSubmit && syncOk;
}

sk_sp<GrGpuBuffer> GrVkGpu::onCreateBuffer(size_t size, GrGpuBufferType type, GrAccessPattern ap) {
    SkASSERT(skia_rs_ganesh_vk_gpu_validate_buffer_access(static_cast<uint32_t>(type), static_cast<uint32_t>(ap)));
    return GrVkBuffer::Make(this, size, type, ap);
}

bool GrVkGpu::onWritePixels(
        GrSurface* surface, SkIRect rect, GrColorType /*surfaceColorType*/, GrColorType srcColorType,
        const GrMipLevel texels[], int mipLevelCount, bool prepForTexSampling) {
    auto* texture = static_cast<GrVkTexture*>(surface->asTexture());
    if (!texture || !mipLevelCount || !texels[0].fPixels) { return false; }
    GrVkImage* texImage = texture->textureImage();
    SkASSERT(!skgpu::VkFormatIsCompressed(texImage->imageFormat()));
    bool success = false;
    if (texImage->isLinearTiled()) {
        if (mipLevelCount > 1) {
            SkDebugf("Can't upload mipmap data to linear tiled texture");
            return false;
        }
        if (VK_IMAGE_LAYOUT_PREINITIALIZED != texImage->currentLayout()) {
            texImage->setImageLayout(this, VK_IMAGE_LAYOUT_GENERAL, VK_ACCESS_HOST_WRITE_BIT,
                                     VK_PIPELINE_STAGE_HOST_BIT, false);
            GrSubmitInfo info;
            info.fSync = GrSyncCpu::kYes;
            if (!this->submitCommandBuffer(info)) { return false; }
        }
        success = this->uploadTexDataLinear(texImage, rect, srcColorType, texels[0].fPixels, texels[0].fRowBytes);
    } else {
        SkASSERT(mipLevelCount <= (int)texImage->mipLevels());
        success = this->uploadTexDataOptimal(texImage, rect, srcColorType, texels, mipLevelCount);
        if (1 == mipLevelCount) { texture->markMipmapsDirty(); }
    }
    if (prepForTexSampling) { set_shader_read(this, texImage); }
    return success;
}

static void add_transfer_dst_buffer_mem_barrier(
        GrVkGpu* gpu, GrVkBuffer* dst, size_t offset, size_t size, bool after) {
    auto plan = skia_rs_ganesh_vk_gpu_plan_buffer_transfer_barrier(
            static_cast<uint32_t>(dst->intendedType()), after);
    if (!plan.needed) { return; }
    VkBufferMemoryBarrier b = {VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER, nullptr,
                               plan.src_access_mask, plan.dst_access_mask,
                               VK_QUEUE_FAMILY_IGNORED, VK_QUEUE_FAMILY_IGNORED,
                               dst->vkBuffer(), offset, size};
    gpu->addBufferMemoryBarrier(plan.src_stage_flags, plan.dst_stage_flags, false, &b);
}

bool GrVkGpu::onTransferFromBufferToBuffer(
        sk_sp<GrGpuBuffer> src, size_t srcOffset, sk_sp<GrGpuBuffer> dst, size_t dstOffset, size_t size) {
    if (!this->currentCommandBuffer()) { return false; }
    VkBufferCopy region = {srcOffset, dstOffset, size};
    auto* vkDst = static_cast<GrVkBuffer*>(dst.get());
    add_transfer_dst_buffer_mem_barrier(this, vkDst, dstOffset, size, false);
    this->currentCommandBuffer()->copyBuffer(this, std::move(src), dst, 1, &region);
    add_transfer_dst_buffer_mem_barrier(this, vkDst, dstOffset, size, true);
    return true;
}

bool GrVkGpu::onTransferPixelsTo(
        GrTexture* texture, SkIRect rect, GrColorType surfaceColorType, GrColorType bufferColorType,
        sk_sp<GrGpuBuffer> transferBuffer, size_t bufferOffset, size_t rowBytes) {
    if (!this->currentCommandBuffer() || !texture || !transferBuffer) { return false; }
    auto copyPlan = skia_rs_ganesh_vk_gpu_plan_transfer_pixels_to(
            GrColorTypeBytesPerPixel(bufferColorType), GrBackendFormatBytesPerPixel(texture->backendFormat()),
            this->vkCaps().transferBufferRowBytesAlignment(), bufferOffset, rowBytes, to_ffi_irect(rect));
    if (!copyPlan.valid) { return false; }
    auto* tex = static_cast<GrVkTexture*>(texture);
    GrVkImage* vkImage = tex->textureImage();
    VkFormat format = vkImage->imageFormat();
    SkASSERT(!skgpu::VkFormatIsCompressed(format));
    if (bufferColorType != this->vkCaps().transferColorType(format, surfaceColorType)) { return false; }
    SkASSERT(skgpu::VkFormatBytesPerBlock(format) == GrColorTypeBytesPerPixel(bufferColorType) &&
             SkIRect::MakeSize(texture->dimensions()).contains(rect));

    VkBufferImageCopy region = make_buf_img_copy(copyPlan);
    set_transfer_dst(this, vkImage);
    this->currentCommandBuffer()->copyBufferToImage(
            this, static_cast<const GrVkBuffer*>(transferBuffer.get())->vkBuffer(),
            vkImage, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
    this->currentCommandBuffer()->addGrBuffer(std::move(transferBuffer));
    tex->markMipmapsDirty();
    return true;
}

bool GrVkGpu::onTransferPixelsFrom(
        GrSurface* surface, SkIRect rect, GrColorType surfaceColorType, GrColorType bufferColorType,
        sk_sp<GrGpuBuffer> transferBuffer, size_t offset) {
    if (!this->currentCommandBuffer() || fProtectedContext == GrProtected::kYes) { return false; }
    SkASSERT(surface && transferBuffer);
    GrVkImage* srcImage;
    if (auto* rt = static_cast<GrVkRenderTarget*>(surface->asRenderTarget())) {
        if (rt->wrapsSecondaryCommandBuffer() || !rt->nonMSAAAttachment()) { return false; }
        srcImage = rt->nonMSAAAttachment();
    } else {
        SkASSERT(surface->asTexture());
        srcImage = static_cast<GrVkTexture*>(surface->asTexture())->textureImage();
    }
    VkFormat format = srcImage->imageFormat();
    if (bufferColorType != this->vkCaps().transferColorType(format, surfaceColorType)) { return false; }
    size_t bpp = GrColorTypeBytesPerPixel(bufferColorType);
    SkASSERT(skgpu::VkFormatBytesPerBlock(format) == bpp && bpp > 0);
    auto copyPlan = skia_rs_ganesh_vk_gpu_plan_transfer_pixels_from(
            bpp, this->vkCaps().transferBufferRowBytesAlignment(), offset, to_ffi_irect(rect));
    if (!copyPlan.valid) { return false; }

    VkBufferImageCopy region = make_buf_img_copy(copyPlan);
    set_transfer_src(this, srcImage);
    this->currentCommandBuffer()->copyImageToBuffer(
            this, srcImage, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, transferBuffer, 1, &region);
    static_cast<GrVkBuffer*>(transferBuffer.get())->addMemoryBarrier(
            VK_ACCESS_TRANSFER_WRITE_BIT, VK_ACCESS_HOST_READ_BIT,
            VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT, false);
    return true;
}

void GrVkGpu::resolveImage(
        GrSurface* dst, GrVkRenderTarget* src, const SkIRect& srcRect, const SkIPoint& dstPoint) {
    if (!this->currentCommandBuffer()) { return; }
    SkASSERT(dst && src && src->colorAttachment() && src->colorAttachment()->numSamples() > 1);
    VkImageResolve info = {{VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, {srcRect.fLeft, srcRect.fTop, 0},
                           {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, {dstPoint.fX, dstPoint.fY, 0},
                           {static_cast<uint32_t>(srcRect.width()), static_cast<uint32_t>(srcRect.height()), 1}};
    GrVkImage* dstImage = dst->asTexture()
                                  ? static_cast<GrVkTexture*>(dst->asTexture())->textureImage()
                                  : static_cast<GrVkRenderTarget*>(dst->asRenderTarget())->nonMSAAAttachment();
    SkASSERT(dstImage);
    set_transfer_dst(this, dstImage);
    set_transfer_src(this, src->colorAttachment());
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(src->colorAttachment()));
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(dst));
    this->currentCommandBuffer()->resolveImage(this, *src->colorAttachment(), *dstImage, 1, &info);
}

void GrVkGpu::onResolveRenderTarget(GrRenderTarget* target, const SkIRect& resolveRect) {
    SkASSERT(target->numSamples() > 1);
    auto* rt = static_cast<GrVkRenderTarget*>(target);
    SkASSERT(rt->colorAttachmentView() && rt->resolveAttachmentView());
    if (!this->vkCaps().renderTargetSupportsDiscardableMSAA(rt)) {
        this->resolveImage(target, rt, resolveRect, SkIPoint::Make(resolveRect.x(), resolveRect.y()));
    }
}

bool GrVkGpu::uploadTexDataLinear(
        GrVkImage* texImage, SkIRect rect, GrColorType dataColorType, const void* data, size_t rowBytes) {
    SkASSERT(data && texImage->isLinearTiled() && SkIRect::MakeSize(texImage->dimensions()).contains(rect));
    SkASSERT(VK_IMAGE_LAYOUT_PREINITIALIZED == texImage->currentLayout() ||
             VK_IMAGE_LAYOUT_GENERAL == texImage->currentLayout());
    const skgpu::VulkanAlloc& alloc = texImage->alloc();
    if (VK_NULL_HANDLE == alloc.fMemory) { return false; }

    uint64_t rowPitch = 0;
    LinearUploadPlan plan = skia_rs_ganesh_vk_gpu_plan_linear_upload_with_layout(
            VkCtx(this), vk_to_u64(texImage->image()), GrColorTypeBytesPerPixel(dataColorType),
            to_ffi_irect(rect), &rowPitch);
    SkASSERT(plan.size + plan.offset <= alloc.fSize);

    auto checkResult = [this](VkResult r) { return this->checkVkResult(r); };
    auto* allocator = this->memoryAllocator();
    void* mapPtr = skgpu::VulkanMemory::MapAlloc(allocator, alloc, checkResult);
    if (!mapPtr) { return false; }
    SkRectMemcpy(reinterpret_cast<char*>(mapPtr) + plan.offset, static_cast<size_t>(rowPitch),
                 data, rowBytes, plan.trim_row_bytes, rect.height());
    skgpu::VulkanMemory::FlushMappedAlloc(allocator, alloc, plan.offset, plan.size, checkResult);
    skgpu::VulkanMemory::UnmapAlloc(allocator, alloc);
    return true;
}

static size_t fill_in_compressed_regions(
        const GrVkCaps& vkCaps, GrStagingBufferManager* sbm, TArray<VkBufferImageCopy>* regions,
        TArray<size_t>* mipOffsets, GrStagingBufferManager::Slice* slice,
        SkTextureCompressionType comp, VkFormat vkFormat, SkISize dims, skgpu::Mipmapped mipmapped) {
    SkASSERT(comp != SkTextureCompressionType::kNone);
    bool isMip = mipmapped == skgpu::Mipmapped::kYes;
    int numMips = skia_rs_ganesh_vk_gpu_compute_total_mip_levels(dims.width(), dims.height(), isMip);
    regions->reserve_exact(regions->size() + numMips);
    mipOffsets->reserve_exact(mipOffsets->size() + numMips);
    size_t bufferSize = SkCompressedDataSize(comp, dims, mipOffsets, isMip);
    SkASSERT(mipOffsets->size() == numMips);
    size_t align = skia_rs_ganesh_vk_gpu_checked_lcm(
            skgpu::VkFormatBytesPerBlock(vkFormat), vkCaps.transferBufferRowBytesAlignment());
    if (align == 0) { return 0; }
    *slice = sbm->allocateStagingBufferSlice(bufferSize, align);
    if (!slice->fBuffer) { return 0; }
    for (int i = 0; i < numMips; ++i) {
        SkISize rev = skgpu::CompressedDimensions(comp, dims);
        regions->push_back({slice->fOffset + (*mipOffsets)[i],
                            static_cast<uint32_t>(rev.width()), static_cast<uint32_t>(rev.height()),
                            {VK_IMAGE_ASPECT_COLOR_BIT, SkToU32(i), 0, 1}, {0, 0, 0},
                            {SkToU32(dims.width()), SkToU32(dims.height()), 1}});
        dims = {std::max(1, dims.width() / 2), std::max(1, dims.height() / 2)};
    }
    return bufferSize;
}

bool GrVkGpu::uploadTexDataOptimal(
        GrVkImage* texImage, SkIRect rect, GrColorType dataColorType,
        const GrMipLevel texels[], int mipLevelCount) {
    if (!this->currentCommandBuffer()) { return false; }
    SkASSERT(!texImage->isLinearTiled() &&
             (mipLevelCount == 1 || rect == SkIRect::MakeSize(texImage->dimensions())) &&
             (mipLevelCount == 1 || mipLevelCount == (int)texImage->mipLevels()) &&
             !rect.isEmpty() && this->vkCaps().surfaceSupportsWritePixels(texImage) &&
             this->vkCaps().isVkFormatTexturable(texImage->imageFormat()));
    size_t bpp = GrColorTypeBytesPerPixel(dataColorType);
    SkASSERT(bpp > 0);
    size_t rowAlign = skia_rs_ganesh_vk_gpu_checked_lcm(bpp, this->vkCaps().transferBufferRowBytesAlignment());
    if (rowAlign == 0) { return false; }
    if (mipLevelCount == 1) { SkASSERT(texels[0].fPixels && texels[0].fRowBytes); }

    TArray<size_t> mipOffsets;
    size_t combinedSize = GrComputeCombinedBufferSize(bpp, rect.size(), &mipOffsets, mipLevelCount, rowAlign);
    if (combinedSize == 0) { return false; }
    auto slice = fStagingBufferManager.allocateStagingBufferSlice(combinedSize, rowAlign);
    if (!slice.fBuffer) { return false; }

    char* buffer = static_cast<char*>(slice.fOffsetMapPtr);
    TArray<VkBufferImageCopy> regions(mipLevelCount);
    int curW = rect.width(), curH = rect.height();
    for (int level = 0; level < mipLevelCount; ++level) {
        if (texels[level].fPixels) {
            auto mp = skia_rs_ganesh_vk_gpu_plan_optimal_upload_mip(
                    bpp, rowAlign, curW, curH, slice.fOffset, mipOffsets[level]);
            if (!mp.valid) { return false; }
            SkRectMemcpy(buffer + mipOffsets[level], mp.aligned_row_bytes,
                         texels[level].fPixels, texels[level].fRowBytes, mp.trim_row_bytes, curH);
            regions.push_back({mp.buffer_offset, mp.buffer_row_length, mp.buffer_image_height,
                               {VK_IMAGE_ASPECT_COLOR_BIT, SkToU32(level), 0, 1},
                               {rect.left(), rect.top(), 0},
                               {static_cast<uint32_t>(curW), static_cast<uint32_t>(curH), 1}});
        }
        curW = std::max(1, curW / 2);
        curH = std::max(1, curH / 2);
    }
    set_transfer_dst(this, texImage);
    this->currentCommandBuffer()->copyBufferToImage(
            this, static_cast<GrVkBuffer*>(slice.fBuffer)->vkBuffer(), texImage,
            VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, regions.size(), regions.begin());
    return true;
}

bool GrVkGpu::uploadTexDataCompressed(
        GrVkImage* uploadTexture, SkTextureCompressionType comp, VkFormat vkFormat,
        SkISize dims, skgpu::Mipmapped mipmapped, const void* data, size_t dataSize) {
    if (!this->currentCommandBuffer() || dims.fWidth == 0 || dims.fHeight == 0) { return false; }
    SkASSERT(data && !uploadTexture->isLinearTiled() &&
             dims.fWidth == uploadTexture->width() && dims.fHeight == uploadTexture->height() &&
             uploadTexture->imageFormat() == vkFormat && this->vkCaps().isVkFormatTexturable(vkFormat));

    GrStagingBufferManager::Slice slice;
    TArray<VkBufferImageCopy> regions;
    TArray<size_t> mipOffsets;
    SkDEBUGCODE(size_t combinedSize =)
    fill_in_compressed_regions(this->vkCaps(), &fStagingBufferManager, &regions, &mipOffsets,
                               &slice, comp, vkFormat, dims, mipmapped);
    if (!slice.fBuffer) { return false; }
    SkASSERT(dataSize == combinedSize);
    memcpy(slice.fOffsetMapPtr, data, dataSize);
    set_transfer_dst(this, uploadTexture);
    this->currentCommandBuffer()->copyBufferToImage(
            this, static_cast<GrVkBuffer*>(slice.fBuffer)->vkBuffer(), uploadTexture,
            VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, regions.size(), regions.begin());
    return true;
}

sk_sp<GrTexture> GrVkGpu::onCreateTexture(
        SkISize dims, const GrBackendFormat& format, GrRenderable renderable, int rtSampleCnt,
        skgpu::Budgeted budgeted, GrProtected isProtected, int mipLevelCount,
        uint32_t levelClearMask, std::string_view label) {
    VkFormat pixelFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &pixelFormat));
    SkASSERT(!skgpu::VkFormatIsCompressed(pixelFormat) && mipLevelCount > 0);
    auto mipStatus = mipLevelCount > 1 ? GrMipmapStatus::kDirty : GrMipmapStatus::kNotAllocated;

    sk_sp<GrVkTexture> tex =
            (renderable == GrRenderable::kYes)
                    ? GrVkTextureRenderTarget::MakeNewTextureRenderTarget(
                              this, budgeted, dims, pixelFormat, mipLevelCount, rtSampleCnt, mipStatus, isProtected, label)
                    : GrVkTexture::MakeNewTexture(
                              this, budgeted, dims, pixelFormat, mipLevelCount, isProtected, mipStatus, label);
    if (!tex) { return nullptr; }
    if (levelClearMask) {
        if (!this->currentCommandBuffer()) { return nullptr; }
        GrVkImage* texImage = tex->textureImage();
        SkiaRsVkMipLevelRange ffiRanges[32];
        size_t n = skia_rs_ganesh_vk_gpu_compute_level_clear_ranges(
                texImage->mipLevels(), levelClearMask, ffiRanges, 32);
        SkASSERT(n > 0);
        STArray<1, VkImageSubresourceRange> ranges;
        ranges.reserve_exact(static_cast<int>(n));
        for (size_t i = 0; i < n; ++i) {
            ranges.push_back({VK_IMAGE_ASPECT_COLOR_BIT, ffiRanges[i].base_mip_level, ffiRanges[i].level_count, 0, 1});
        }
        static constexpr VkClearColorValue kZero = {};
        set_transfer_dst(this, texImage);
        this->currentCommandBuffer()->clearColorImage(this, texImage, &kZero, ranges.size(), ranges.begin());
    }
    return tex;
}

sk_sp<GrTexture> GrVkGpu::onCreateCompressedTexture(
        SkISize dims, const GrBackendFormat& format, skgpu::Budgeted budgeted,
        skgpu::Mipmapped mipmapped, GrProtected isProtected, const void* data, size_t dataSize) {
    VkFormat pixelFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &pixelFormat));
    SkASSERT(skgpu::VkFormatIsCompressed(pixelFormat));
    int numMips = skia_rs_ganesh_vk_gpu_compute_total_mip_levels(
            dims.width(), dims.height(), mipmapped == skgpu::Mipmapped::kYes);
    auto mipStatus = (mipmapped == skgpu::Mipmapped::kYes) ? GrMipmapStatus::kValid : GrMipmapStatus::kNotAllocated;
    auto tex = GrVkTexture::MakeNewTexture(this, budgeted, dims, pixelFormat, numMips, isProtected,
                                           mipStatus, "VkGpu_CreateCompressedTexture");
    return (tex && this->uploadTexDataCompressed(tex->textureImage(), GrBackendFormatToCompressionType(format),
                                                 pixelFormat, dims, mipmapped, data, dataSize))
                   ? tex
                   : nullptr;
}

bool GrVkGpu::updateBuffer(sk_sp<GrVkBuffer> buffer, const void* src, VkDeviceSize offset, VkDeviceSize size) {
    if (!this->currentCommandBuffer()) { return false; }
    auto* raw = buffer.get();
    add_transfer_dst_buffer_mem_barrier(this, raw, offset, size, false);
    this->currentCommandBuffer()->updateBuffer(this, std::move(buffer), offset, size, src);
    add_transfer_dst_buffer_mem_barrier(this, raw, offset, size, true);
    return true;
}

bool GrVkGpu::zeroBuffer(sk_sp<GrGpuBuffer> buffer) {
    if (!this->currentCommandBuffer()) { return false; }
    auto* raw = static_cast<GrVkBuffer*>(buffer.get());
    size_t sz = buffer->size();
    add_transfer_dst_buffer_mem_barrier(this, raw, 0, sz, false);
    this->currentCommandBuffer()->fillBuffer(this, std::move(buffer), 0, sz, 0);
    add_transfer_dst_buffer_mem_barrier(this, raw, 0, sz, true);
    return true;
}

static bool check_image_info(const GrVkCaps& caps, const GrVkImageInfo& info, bool needsAlloc, uint32_t qIdx) {
    return skia_rs_ganesh_vk_gpu_check_image_info(
            VK_NULL_HANDLE != info.fImage, VK_NULL_HANDLE != info.fAlloc.fMemory, needsAlloc,
            static_cast<uint32_t>(info.fImageLayout), caps.supportsSwapchain(), info.fCurrentQueueFamily,
            static_cast<uint32_t>(info.fSharingMode), qIdx, info.fYcbcrConversionInfo.isValid(),
            caps.supportsYcbcrConversion(),
            info.fYcbcrConversionInfo.isValid() && info.fYcbcrConversionInfo.hasExternalFormat(),
            info.fImageUsageFlags);
}

static bool check_tex_image_info(const GrVkCaps& caps, const GrVkImageInfo& info) {
    return skia_rs_ganesh_vk_gpu_check_tex_image_info(
            info.fSampleCount,
            info.fYcbcrConversionInfo.isValid() && info.fYcbcrConversionInfo.hasExternalFormat(),
            static_cast<uint32_t>(info.fImageTiling), caps.isVkFormatTexturable(info.fFormat),
            caps.isVkFormatTexturableLinearly(info.fFormat), caps.supportsDRMFormatModifiers(),
            info.fImageUsageFlags);
}

static bool check_rt_image_info(const GrVkCaps& caps, const GrVkImageInfo& info, bool resolveOnly) {
    return skia_rs_ganesh_vk_gpu_check_rt_image_info(
            caps.isFormatRenderable(info.fFormat, info.fSampleCount), resolveOnly, info.fImageUsageFlags);
}

sk_sp<GrTexture> GrVkGpu::onWrapBackendTexture(
        const GrBackendTexture& tex, GrWrapOwnership ownership, GrWrapCacheable cacheable, GrIOType ioType) {
    GrVkImageInfo info;
    if (!GrBackendTextures::GetVkImageInfo(tex, &info) ||
        !check_image_info(this->vkCaps(), info, kAdopt_GrWrapOwnership == ownership, this->queueIndex()) ||
        !check_tex_image_info(this->vkCaps(), info) ||
        (tex.isProtected() && fProtectedContext == GrProtected::kNo)) {
        return nullptr;
    }
    auto ms = tex.getMutableState();
    SkASSERT(ms);
    return GrVkTexture::MakeWrappedTexture(this, tex.dimensions(), ownership, cacheable, ioType, info, std::move(ms));
}

sk_sp<GrTexture> GrVkGpu::onWrapCompressedBackendTexture(
        const GrBackendTexture& tex, GrWrapOwnership ownership, GrWrapCacheable cacheable) {
    return this->onWrapBackendTexture(tex, ownership, cacheable, kRead_GrIOType);
}

sk_sp<GrTexture> GrVkGpu::onWrapRenderableBackendTexture(
        const GrBackendTexture& tex, int sampleCnt, GrWrapOwnership ownership, GrWrapCacheable cacheable) {
    GrVkImageInfo info;
    if (!GrBackendTextures::GetVkImageInfo(tex, &info) ||
        !check_image_info(this->vkCaps(), info, kAdopt_GrWrapOwnership == ownership, this->queueIndex()) ||
        !check_tex_image_info(this->vkCaps(), info) ||
        !check_rt_image_info(this->vkCaps(), info, sampleCnt > 1) ||
        (tex.isProtected() && fProtectedContext == GrProtected::kNo)) {
        return nullptr;
    }
    sampleCnt = this->vkCaps().getRenderTargetSampleCount(sampleCnt, info.fFormat);
    auto ms = tex.getMutableState();
    SkASSERT(ms);
    return GrVkTextureRenderTarget::MakeWrappedTextureRenderTarget(
            this, tex.dimensions(), sampleCnt, ownership, cacheable, info, std::move(ms));
}

sk_sp<GrRenderTarget> GrVkGpu::onWrapBackendRenderTarget(const GrBackendRenderTarget& rt) {
    GrVkImageInfo info;
    if (!GrBackendRenderTargets::GetVkImageInfo(rt, &info) ||
        !check_image_info(this->vkCaps(), info, false, this->queueIndex()) ||
        !check_rt_image_info(this->vkCaps(), info, false) ||
        (rt.isProtected() && fProtectedContext == GrProtected::kNo)) {
        return nullptr;
    }
    auto ms = rt.getMutableState();
    SkASSERT(ms);
    auto tgt = GrVkRenderTarget::MakeWrappedRenderTarget(this, rt.dimensions(), rt.sampleCnt(), info, std::move(ms));
    SkASSERT(!rt.stencilBits() && (!tgt || tgt->canAttemptStencilAttachment(tgt->numSamples() > 1)));
    return tgt;
}

sk_sp<GrRenderTarget> GrVkGpu::onWrapVulkanSecondaryCBAsRenderTarget(
        const SkImageInfo& imageInfo, const GrVkDrawableInfo& vkInfo) {
    int maxSz = this->caps()->maxTextureSize();
    if (imageInfo.width() > maxSz || imageInfo.height() > maxSz ||
        !GrBackendFormats::MakeVk(vkInfo.fFormat).isValid() ||
        !this->vkCaps().getRenderTargetSampleCount(1, vkInfo.fFormat)) {
        return nullptr;
    }
    return GrVkRenderTarget::MakeSecondaryCBRenderTarget(this, imageInfo.dimensions(), vkInfo);
}

bool GrVkGpu::loadMSAAFromResolve(
        GrVkCommandBuffer* cb, const GrVkRenderPass& rp, GrAttachment* dst, GrVkImage* src, const SkIRect& rect) {
    return fMSAALoadManager.loadMSAAFromResolve(this, cb, rp, dst, src, rect);
}

bool GrVkGpu::onRegenerateMipMapLevels(GrTexture* tex) {
    if (!this->currentCommandBuffer()) { return false; }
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
    SkASSERT(levelCount == vkTex->mipLevels() && GrVkFormatIsSupported(vkTex->imageFormat()));
    set_transfer_dst(this, vkTex);

    VkImageMemoryBarrier barrier = {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, nullptr,
                                    VK_ACCESS_TRANSFER_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT,
                                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                    VK_QUEUE_FAMILY_IGNORED, VK_QUEUE_FAMILY_IGNORED,
                                    vkTex->image(), {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
    SkiaRsVkMipmapBlitStep steps[32];
    size_t numSteps = skia_rs_ganesh_vk_gpu_plan_mipmap_steps(tex->width(), tex->height(), levelCount, steps, 32);

    for (size_t i = 0; i < numSteps; ++i) {
        const auto& s = steps[i];
        barrier.subresourceRange.baseMipLevel = s.src_mip_level;
        this->addImageMemoryBarrier(vkTex->resource(), VK_PIPELINE_STAGE_TRANSFER_BIT,
                                    VK_PIPELINE_STAGE_TRANSFER_BIT, false, &barrier);
        VkImageBlit blit = {{VK_IMAGE_ASPECT_COLOR_BIT, s.src_mip_level, 0, 1},
                            {{0, 0, 0}, {s.src_width, s.src_height, 1}},
                            {VK_IMAGE_ASPECT_COLOR_BIT, s.dst_mip_level, 0, 1},
                            {{0, 0, 0}, {s.dst_width, s.dst_height, 1}}};
        this->currentCommandBuffer()->blitImage(
                this, vkTex->resource(), vkTex->image(), VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                vkTex->resource(), vkTex->image(), VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                1, &blit, VK_FILTER_LINEAR);
    }
    if (levelCount > 1) {
        barrier.subresourceRange.baseMipLevel = levelCount - 1;
        this->addImageMemoryBarrier(vkTex->resource(), VK_PIPELINE_STAGE_TRANSFER_BIT,
                                    VK_PIPELINE_STAGE_TRANSFER_BIT, false, &barrier);
        vkTex->updateImageLayout(VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL);
    }
    return true;
}

sk_sp<GrAttachment> GrVkGpu::makeStencilAttachment(
        const GrBackendFormat& /*colorFormat*/, SkISize dims, int numStencilSamples) {
    fStats.incStencilAttachmentCreates();
    return GrVkImage::MakeStencil(this, dims, numStencilSamples, this->vkCaps().preferredStencilFormat());
}

sk_sp<GrAttachment> GrVkGpu::makeMSAAAttachment(
        SkISize dims, const GrBackendFormat& format, int numSamples,
        GrProtected isProtected, GrMemoryless memoryless) {
    VkFormat pixelFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &pixelFormat));
    SkASSERT(!skgpu::VkFormatIsCompressed(pixelFormat) &&
             this->vkCaps().isFormatRenderable(pixelFormat, numSamples));
    fStats.incMSAAAttachmentCreates();
    return GrVkImage::MakeMSAA(this, dims, numSamples, pixelFormat, isProtected, memoryless);
}

bool GrVkGpu::createVkImageForBackendSurface(
        VkFormat vkFormat, SkISize dims, int sampleCnt, GrTexturable texturable,
        GrRenderable renderable, skgpu::Mipmapped mipmapped, GrVkImageInfo* info, GrProtected isProtected) {
    SkASSERT(texturable == GrTexturable::kYes || renderable == GrRenderable::kYes);
    int resolvedSamples = (renderable == GrRenderable::kYes)
                                  ? fVkCaps->getRenderTargetSampleCount(sampleCnt, vkFormat)
                                  : sampleCnt;
    auto plan = skia_rs_ganesh_vk_gpu_plan_backend_surface_image(
            fProtectedContext == GrProtected::kYes, isProtected == GrProtected::kYes,
            texturable == GrTexturable::kYes, renderable == GrRenderable::kYes,
            fVkCaps->isVkFormatTexturable(vkFormat), sampleCnt, resolvedSamples,
            dims.width(), dims.height(), mipmapped == skgpu::Mipmapped::kYes);
    if (!plan.valid) { return false; }

    GrVkImage::ImageDesc desc;
    desc.fImageType = VK_IMAGE_TYPE_2D; desc.fFormat = vkFormat;
    desc.fWidth = dims.width(); desc.fHeight = dims.height();
    desc.fLevels = plan.num_mip_levels; desc.fSamples = plan.sample_count;
    desc.fImageTiling = VK_IMAGE_TILING_OPTIMAL; desc.fUsageFlags = plan.usage_flags;
    desc.fMemProps = VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT; desc.fIsProtected = fProtectedContext;
    if (!GrVkImage::InitImageInfo(this, desc, info)) {
        SkDebugf("Failed to init image info\n");
        return false;
    }
    return true;
}

bool GrVkGpu::onClearBackendTexture(
        const GrBackendTexture& backendTexture, sk_sp<skgpu::RefCntedCallback> finishedCallback,
        std::array<float, 4> color) {
    GrVkImageInfo info;
    auto texture = wrap_backend_tex_rw(this, backendTexture, backendTexture.getMutableState(), &info);
    auto* cmdBuffer = this->currentCommandBuffer();
    if (!texture || !cmdBuffer) { return false; }
    GrVkImage* img = texture->textureImage();
    SkASSERT(!skgpu::VkFormatIsCompressed(info.fFormat));
    set_transfer_dst(this, img);
    VkClearColorValue vkColor = {{color[0], color[1], color[2], color[3]}};
    VkImageSubresourceRange range = {VK_IMAGE_ASPECT_COLOR_BIT, 0, info.fLevelCount, 0, 1};
    cmdBuffer->clearColorImage(this, img, &vkColor, 1, &range);
    set_shader_read(this, img);
    if (finishedCallback) { this->addFinishedCallback(std::move(finishedCallback)); }
    return true;
}

GrBackendTexture GrVkGpu::onCreateBackendTexture(
        SkISize dims, const GrBackendFormat& format, GrRenderable renderable,
        skgpu::Mipmapped mipmapped, GrProtected isProtected, std::string_view /*label*/) {
    VkFormat vkFormat;
    if (fProtectedContext != isProtected || !GrBackendFormats::AsVkFormat(format, &vkFormat) ||
        !this->vkCaps().isVkFormatTexturable(vkFormat) || skgpu::VkFormatNeedsYcbcrSampler(vkFormat)) {
        return {};
    }
    GrVkImageInfo info;
    if (!this->createVkImageForBackendSurface(
                vkFormat, dims, 1, GrTexturable::kYes, renderable, mipmapped, &info, isProtected)) {
        return {};
    }
    return GrBackendTextures::MakeVk(dims.width(), dims.height(), info);
}

GrBackendTexture GrVkGpu::onCreateCompressedBackendTexture(
        SkISize dims, const GrBackendFormat& format, skgpu::Mipmapped mipmapped, GrProtected isProtected) {
    return this->onCreateBackendTexture(
            dims, format, GrRenderable::kNo, mipmapped, isProtected, "VkGpu_CreateCompressedBackendTexture");
}

bool GrVkGpu::onUpdateCompressedBackendTexture(
        const GrBackendTexture& backendTexture, sk_sp<skgpu::RefCntedCallback> finishedCallback,
        const void* data, size_t size) {
    GrVkImageInfo info;
    auto texture = wrap_backend_tex_rw(this, backendTexture, backendTexture.getMutableState(), &info);
    auto* cmdBuffer = this->currentCommandBuffer();
    if (!texture || !cmdBuffer) { return false; }
    GrVkImage* img = texture->textureImage();
    set_transfer_dst(this, img);

    TArray<VkBufferImageCopy> regions;
    TArray<size_t> mipOffsets;
    GrStagingBufferManager::Slice slice;
    fill_in_compressed_regions(this->vkCaps(), &fStagingBufferManager, &regions, &mipOffsets, &slice,
                               GrBackendFormatToCompressionType(backendTexture.getBackendFormat()),
                               info.fFormat, backendTexture.dimensions(), backendTexture.fMipmapped);
    if (!slice.fBuffer) { return false; }
    memcpy(slice.fOffsetMapPtr, data, size);
    cmdBuffer->addGrSurface(texture);
    cmdBuffer->copyBufferToImage(this, static_cast<GrVkBuffer*>(slice.fBuffer)->vkBuffer(),
                                 img, img->currentLayout(), regions.size(), regions.begin());
    set_shader_read(this, img);
    if (finishedCallback) { this->addFinishedCallback(std::move(finishedCallback)); }
    return true;
}

static void set_layout_and_queue_from_mutable_state(
        GrVkGpu* gpu, GrVkImage* img, VkImageLayout newLayout, uint32_t newQueueFamilyIndex) {
    auto plan = skia_rs_ganesh_vk_gpu_plan_mutable_state_transition(
            static_cast<uint32_t>(img->currentLayout()), img->currentQueueFamilyIndex(),
            static_cast<uint32_t>(newLayout), newQueueFamilyIndex);
    if (!plan.should_apply) { return; }
    auto layout = static_cast<VkImageLayout>(plan.resolved_layout);
    img->setImageLayoutAndQueueIndex(gpu, layout, GrVkImage::LayoutToSrcAccessMask(layout),
                                     GrVkImage::LayoutToPipelineSrcStageFlags(layout), false,
                                     plan.resolved_queue_family);
}

bool GrVkGpu::setBackendSurfaceState(
        GrVkImageInfo info, sk_sp<skgpu::MutableTextureState> currentState, SkISize dims,
        VkImageLayout newLayout, uint32_t newQueueFamilyIndex,
        skgpu::MutableTextureState* previousState, sk_sp<skgpu::RefCntedCallback> finishedCallback) {
    auto tex = GrVkImage::MakeWrapped(this, dims, info, std::move(currentState),
                                      GrVkImage::UsageFlags::kColorAttachment, kBorrow_GrWrapOwnership,
                                      GrWrapCacheable::kNo, "VkGpu_SetBackendSurfaceState", false);
    SkASSERT(tex);
    if (!tex) { return false; }
    if (previousState) { previousState->set(*tex->getMutableState()); }
    set_layout_and_queue_from_mutable_state(this, tex.get(), newLayout, newQueueFamilyIndex);
    if (finishedCallback) { this->addFinishedCallback(std::move(finishedCallback)); }
    return true;
}

bool GrVkGpu::setBackendTextureState(
        const GrBackendTexture& tex, const skgpu::MutableTextureState& newState,
        skgpu::MutableTextureState* prevState, sk_sp<skgpu::RefCntedCallback> cb) {
    GrVkImageInfo info;
    SkAssertResult(GrBackendTextures::GetVkImageInfo(tex, &info));
    auto cur = tex.getMutableState();
    SkASSERT(cur && newState.isValid() && newState.backend() == skgpu::BackendApi::kVulkan);
    return this->setBackendSurfaceState(info, std::move(cur), tex.dimensions(),
                                        skgpu::MutableTextureStates::GetVkImageLayout(newState),
                                        skgpu::MutableTextureStates::GetVkQueueFamilyIndex(newState),
                                        prevState, std::move(cb));
}

bool GrVkGpu::setBackendRenderTargetState(
        const GrBackendRenderTarget& rt, const skgpu::MutableTextureState& newState,
        skgpu::MutableTextureState* prevState, sk_sp<skgpu::RefCntedCallback> cb) {
    GrVkImageInfo info;
    SkAssertResult(GrBackendRenderTargets::GetVkImageInfo(rt, &info));
    auto cur = rt.getMutableState();
    SkASSERT(cur && newState.backend() == skgpu::BackendApi::kVulkan);
    return this->setBackendSurfaceState(info, std::move(cur), rt.dimensions(),
                                        skgpu::MutableTextureStates::GetVkImageLayout(newState),
                                        skgpu::MutableTextureStates::GetVkQueueFamilyIndex(newState),
                                        prevState, std::move(cb));
}

void GrVkGpu::xferBarrier(GrRenderTarget* rt, GrXferBarrierType barrierType) {
    SkASSERT(barrierType == kBlend_GrXferBarrierType || barrierType == kTexture_GrXferBarrierType);
    auto plan = skia_rs_ganesh_vk_gpu_plan_xfer_barrier(static_cast<uint32_t>(barrierType));
    GrVkImage* img = static_cast<GrVkRenderTarget*>(rt)->colorAttachment();
    VkImageMemoryBarrier b = {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, nullptr,
                              plan.src_access, plan.dst_access, img->currentLayout(), img->currentLayout(),
                              VK_QUEUE_FAMILY_IGNORED, VK_QUEUE_FAMILY_IGNORED, img->image(),
                              {VK_IMAGE_ASPECT_COLOR_BIT, 0, img->mipLevels(), 0, 1}};
    this->addImageMemoryBarrier(img->resource(), plan.src_stage, plan.dst_stage, plan.by_region, &b);
}

void GrVkGpu::onDeleteBackendTexture(const GrBackendTexture& tex) {
    SkASSERT(GrBackendApi::kVulkan == tex.fBackend);
    GrVkImageInfo info;
    if (GrBackendTextures::GetVkImageInfo(tex, &info)) {
        GrVkImage::DestroyImageInfo(this, const_cast<GrVkImageInfo*>(&info));
    }
}

bool GrVkGpu::compile(const GrProgramDesc& desc, const GrProgramInfo& programInfo) {
    GrVkRenderPass::AttachmentsDescriptor attDesc;
    GrVkRenderPass::AttachmentFlags attFlags;
    GrVkRenderTarget::ReconstructAttachmentsDescriptor(this->vkCaps(), programInfo, &attDesc, &attFlags);
    auto plan = skia_rs_ganesh_vk_gpu_plan_compile_rp(
            static_cast<uint32_t>(programInfo.renderPassBarriers()),
            this->vkCaps().programInfoWillUseDiscardableMSAA(programInfo),
            static_cast<uint32_t>(programInfo.colorLoadOp()));
    sk_sp<const GrVkRenderPass> rp(this->resourceProvider().findCompatibleRenderPass(
            &attDesc, attFlags, static_cast<GrVkRenderPass::SelfDependencyFlags>(plan.self_dep_flags),
            static_cast<GrVkRenderPass::LoadFromResolve>(plan.load_from_resolve)));
    if (!rp) { return false; }
    GrThreadSafePipelineBuilder::Stats::ProgramCacheResult stat;
    auto* ps = this->resourceProvider().findOrCreateCompatiblePipelineState(
            desc, programInfo, rp->vkRenderPass(), &stat);
    return ps && stat != GrThreadSafePipelineBuilder::Stats::ProgramCacheResult::kHit;
}

#if defined(GPU_TEST_UTILS)
bool GrVkGpu::isTestingOnlyBackendTexture(const GrBackendTexture& tex) const {
    SkASSERT(GrBackendApi::kVulkan == tex.fBackend);
    GrVkImageInfo backend;
    if (!GrBackendTextures::GetVkImageInfo(tex, &backend) || !backend.fImage || !backend.fAlloc.fMemory) {
        return false;
    }
    return skia_rs_ganesh_vk_gpu_is_testing_only_tex(VkCtx(this), vk_to_u64(backend.fImage));
}

GrBackendRenderTarget GrVkGpu::createTestingOnlyBackendRenderTarget(
        SkISize dims, GrColorType ct, int sampleCnt, GrProtected isProtected) {
    if (dims.width() > this->caps()->maxRenderTargetSize() ||
        dims.height() > this->caps()->maxRenderTargetSize()) {
        return {};
    }
    GrVkImageInfo info;
    if (!this->createVkImageForBackendSurface(
                this->vkCaps().getFormatFromColorType(ct), dims, sampleCnt,
                GrTexturable::kNo, GrRenderable::kYes, skgpu::Mipmapped::kNo, &info, isProtected)) {
        return {};
    }
    return GrBackendRenderTargets::MakeVk(dims.width(), dims.height(), info);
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

void GrVkGpu::addBufferMemoryBarrier(
        const GrManagedResource* res, VkPipelineStageFlags src, VkPipelineStageFlags dst,
        bool byRegion, VkBufferMemoryBarrier* b) const {
    if (!this->currentCommandBuffer()) { return; }
    SkASSERT(res);
    this->currentCommandBuffer()->pipelineBarrier(
            this, res, src, dst, byRegion, GrVkCommandBuffer::kBufferMemory_BarrierType, b);
}

void GrVkGpu::addBufferMemoryBarrier(
        VkPipelineStageFlags src, VkPipelineStageFlags dst, bool byRegion, VkBufferMemoryBarrier* b) const {
    if (this->currentCommandBuffer()) {
        this->currentCommandBuffer()->pipelineBarrier(
                this, nullptr, src, dst, byRegion, GrVkCommandBuffer::kBufferMemory_BarrierType, b);
    }
}

void GrVkGpu::addImageMemoryBarrier(
        const GrManagedResource* res, VkPipelineStageFlags src, VkPipelineStageFlags dst,
        bool byRegion, VkImageMemoryBarrier* b) const {
    if (!this->currentCommandBuffer()) { return; }
    SkASSERT(res);
    this->currentCommandBuffer()->pipelineBarrier(
            this, res, src, dst, byRegion, GrVkCommandBuffer::kImageMemory_BarrierType, b);
}

void GrVkGpu::prepareSurfacesForBackendAccessAndStateUpdates(
        SkSpan<GrSurfaceProxy*> proxies, SkSurfaces::BackendSurfaceAccess access,
        const skgpu::MutableTextureState* newState) {
    if (proxies.empty() || (access != SkSurfaces::BackendSurfaceAccess::kPresent && !newState)) {
        return;
    }
    SkASSERT(!newState || (proxies.size() == 1 && access == SkSurfaces::BackendSurfaceAccess::kNoAccess));
    for (GrSurfaceProxy* proxy : proxies) {
        SkASSERT(proxy->isInstantiated());
        GrVkImage* img = proxy->peekTexture()
                                 ? static_cast<GrVkTexture*>(proxy->peekTexture())->textureImage()
                                 : static_cast<GrVkRenderTarget*>(proxy->peekRenderTarget())->externalAttachment();
        if (newState) {
            set_layout_and_queue_from_mutable_state(
                    this, img, skgpu::MutableTextureStates::GetVkImageLayout(newState),
                    skgpu::MutableTextureStates::GetVkQueueFamilyIndex(newState));
        } else {
            SkASSERT(access == SkSurfaces::BackendSurfaceAccess::kPresent);
            img->prepareForPresent(this);
        }
    }
}

void GrVkGpu::addFinishedCallback(sk_sp<skgpu::RefCntedCallback> cb) {
    SkASSERT(cb);
    fResourceProvider.addFinishedProcToActiveCommandBuffers(std::move(cb));
}
void GrVkGpu::takeOwnershipOfBuffer(sk_sp<GrGpuBuffer> buf) {
    this->currentCommandBuffer()->addGrBuffer(std::move(buf));
}
bool GrVkGpu::onSubmitToGpu(const GrSubmitInfo& info) { return this->submitCommandBuffer(info); }

void GrVkGpu::finishOutstandingGpuWork() {
    int32_t res = skia_rs_ganesh_vk_gpu_queue_wait_idle(VkCtx(this), fQueue);
    if (this->vkCaps().mustSyncCommandBuffersWithQueue()) {
        fResourceProvider.forceSyncAllCommandBuffers();
    }
    skia_rs_ganesh_vk_gpu_maybe_sleep_after_queue_wait(
            this->vkCaps().sleepAfterLostDeviceWait(), res, this->isDeviceLost());
}

void GrVkGpu::onReportSubmitHistograms() {
#if SK_HISTOGRAMS_ENABLED
    auto [allocatedMemory, usedMemory] = fMemoryAllocator->totalAllocatedAndUsedMemory();
    SkASSERT(usedMemory <= allocatedMemory);
    if (allocatedMemory > 0) {
        SK_HISTOGRAM_PERCENTAGE("VulkanMemoryAllocator.PercentUsed", (usedMemory * 100) / allocatedMemory);
    }
    SK_HISTOGRAM_MEMORY_KB("VulkanMemoryAllocator.AmountAllocated", allocatedMemory >> 10);
#endif
}

void GrVkGpu::copySurfaceAsCopyImage(
        GrSurface* dst, GrSurface* src, GrVkImage* dstImage, GrVkImage* srcImage,
        const SkIRect& srcRect, const SkIPoint& dstPoint) {
    if (!this->currentCommandBuffer()) { return; }
#ifdef SK_DEBUG
    VkFormat srcFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(dst->backendFormat(), &srcFormat));
    SkASSERT(this->vkCaps().canCopyImage(dstImage->imageFormat(), dstImage->numSamples(),
                                         dstImage->ycbcrConversionInfo().isValid(),
                                         srcFormat, srcImage->numSamples(),
                                         srcImage->ycbcrConversionInfo().isValid()));
#endif
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return;
    }
    set_transfer_dst(this, dstImage);
    set_transfer_src(this, srcImage);
    VkImageCopy region = {{VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, {srcRect.fLeft, srcRect.fTop, 0},
                          {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1}, {dstPoint.fX, dstPoint.fY, 0},
                          {static_cast<uint32_t>(srcRect.width()), static_cast<uint32_t>(srcRect.height()), 1}};
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(src));
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(dst));
    this->currentCommandBuffer()->copyImage(this, srcImage, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                            dstImage, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
    SkIRect dstRect = SkIRect::MakeXYWH(dstPoint.fX, dstPoint.fY, srcRect.width(), srcRect.height());
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

void GrVkGpu::copySurfaceAsBlit(
        GrSurface* dst, GrSurface* src, GrVkImage* dstImage, GrVkImage* srcImage,
        const SkIRect& srcRect, const SkIRect& dstRect, GrSamplerState::Filter filter) {
    if (!this->currentCommandBuffer()) { return; }
#ifdef SK_DEBUG
    VkFormat srcFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(dst->backendFormat(), &srcFormat));
    SkASSERT(this->vkCaps().canCopyAsBlit(dstImage->imageFormat(), dstImage->numSamples(),
                                          dstImage->isLinearTiled(), dstImage->ycbcrConversionInfo().isValid(),
                                          srcFormat, srcImage->numSamples(),
                                          srcImage->isLinearTiled(), srcImage->ycbcrConversionInfo().isValid()));
#endif
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return;
    }
    set_transfer_dst(this, dstImage);
    set_transfer_src(this, srcImage);
    VkImageBlit region = {{VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
                          {{srcRect.fLeft, srcRect.fTop, 0}, {srcRect.fRight, srcRect.fBottom, 1}},
                          {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
                          {{dstRect.fLeft, dstRect.fTop, 0}, {dstRect.fRight, dstRect.fBottom, 1}}};
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(src));
    this->currentCommandBuffer()->addGrSurface(sk_ref_sp<const GrSurface>(dst));
    this->currentCommandBuffer()->blitImage(
            this, *srcImage, *dstImage, 1, &region,
            filter == GrSamplerState::Filter::kNearest ? VK_FILTER_NEAREST : VK_FILTER_LINEAR);
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

void GrVkGpu::copySurfaceAsResolve(
        GrSurface* dst, GrSurface* src, const SkIRect& srcRect, const SkIPoint& dstPoint) {
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return;
    }
    this->resolveImage(dst, static_cast<GrVkRenderTarget*>(src->asRenderTarget()), srcRect, dstPoint);
    SkIRect dstRect = SkIRect::MakeXYWH(dstPoint.fX, dstPoint.fY, srcRect.width(), srcRect.height());
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

bool GrVkGpu::onCopySurface(
        GrSurface* dst, const SkIRect& dstRect, GrSurface* src, const SkIRect& srcRect,
        GrSamplerState::Filter filter) {
#ifdef SK_DEBUG
    if (auto* rt = static_cast<GrVkRenderTarget*>(src->asRenderTarget())) { SkASSERT(!rt->wrapsSecondaryCommandBuffer()); }
    if (auto* rt = static_cast<GrVkRenderTarget*>(dst->asRenderTarget())) { SkASSERT(!rt->wrapsSecondaryCommandBuffer()); }
#endif
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return false;
    }
    auto extract = [this](GrSurface* s, bool rejectExternal) -> GrVkImage* {
        if (GrRenderTarget* rt = s->asRenderTarget()) {
            auto* vkRT = static_cast<GrVkRenderTarget*>(rt);
            if (rejectExternal && vkRT->wrapsSecondaryCommandBuffer()) { return nullptr; }
            return this->vkCaps().renderTargetSupportsDiscardableMSAA(vkRT)
                           ? vkRT->resolveAttachment() : vkRT->colorAttachment();
        }
        return s->asTexture() ? static_cast<GrVkTexture*>(s->asTexture())->textureImage()
                              : static_cast<GrVkImage*>(s);
    };
    GrVkImage* dstImg = extract(dst, true);
    if (!dstImg) { return false; }
    GrVkImage* srcImg = extract(src, false);

    VkFormat dFmt = dstImg->imageFormat(), sFmt = srcImg->imageFormat();
    int dSamp = dstImg->numSamples(), sSamp = srcImg->numSamples();
    bool dYcbcr = dstImg->ycbcrConversionInfo().isValid(), sYcbcr = srcImg->ycbcrConversionInfo().isValid();
    const GrVkCaps& caps = this->vkCaps();
    uint32_t strategy = skia_rs_ganesh_vk_gpu_select_copy_strategy(
            to_ffi_irect(srcRect), to_ffi_irect(dstRect),
            caps.canCopyAsResolve(dFmt, dSamp, dYcbcr, sFmt, sSamp, sYcbcr),
            caps.canCopyImage(dFmt, dSamp, dYcbcr, sFmt, sSamp, sYcbcr),
            caps.canCopyAsBlit(dFmt, dSamp, dstImg->isLinearTiled(), dYcbcr,
                               sFmt, sSamp, srcImg->isLinearTiled(), sYcbcr));
    switch (strategy) {
        case 1: this->copySurfaceAsResolve(dst, src, srcRect, dstRect.topLeft()); return true;
        case 2: this->copySurfaceAsCopyImage(dst, src, dstImg, srcImg, srcRect, dstRect.topLeft()); return true;
        case 3: this->copySurfaceAsBlit(dst, src, dstImg, srcImg, srcRect, dstRect, filter); return true;
        default: return false;
    }
}

bool GrVkGpu::onReadPixels(
        GrSurface* surface, SkIRect rect, GrColorType surfaceColorType, GrColorType dstColorType,
        void* buffer, size_t rowBytes) {
    if (surface->isProtected() || !this->currentCommandBuffer()) { return false; }
    GrVkImage* img = nullptr;
    if (auto* rt = static_cast<GrVkRenderTarget*>(surface->asRenderTarget())) {
        if (rt->wrapsSecondaryCommandBuffer()) { return false; }
        img = rt->nonMSAAAttachment();
    } else {
        img = static_cast<GrVkTexture*>(surface->asTexture())->textureImage();
    }
    if (!img || dstColorType == GrColorType::kUnknown ||
        dstColorType != this->vkCaps().transferColorType(img->imageFormat(), surfaceColorType)) {
        return false;
    }
    set_transfer_src(this, img);

    auto plan = skia_rs_ganesh_vk_gpu_plan_read_pixels(
            GrColorTypeBytesPerPixel(dstColorType), skgpu::VkFormatBytesPerBlock(img->imageFormat()),
            this->vkCaps().transferBufferRowBytesAlignment(), to_ffi_irect(rect));
    if (!plan.valid) { return false; }

    auto xferBuf = this->getContext()->priv().resourceProvider()->createBuffer(
            plan.total_buffer_size, GrGpuBufferType::kXferGpuToCpu, kDynamic_GrAccessPattern,
            GrResourceProvider::ZeroInit::kNo);
    if (!xferBuf) { return false; }
    VkBufferImageCopy region = {0, plan.buffer_row_length, 0, {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1},
                                {plan.image_offset_x, plan.image_offset_y, 0},
                                {plan.image_extent_w, plan.image_extent_h, 1}};
    this->currentCommandBuffer()->copyImageToBuffer(
            this, img, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, xferBuf, 1, &region);
    static_cast<GrVkBuffer*>(xferBuf.get())->addMemoryBarrier(
            VK_ACCESS_TRANSFER_WRITE_BIT, VK_ACCESS_HOST_READ_BIT,
            VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT, false);

    GrSubmitInfo submitInfo;
    submitInfo.fSync = GrSyncCpu::kYes;
    if (!this->submitCommandBuffer(submitInfo)) { return false; }
    void* mapped = xferBuf->map();
    if (!mapped) { return false; }
    SkRectMemcpy(buffer, rowBytes, mapped, plan.trans_buffer_row_bytes, plan.tight_row_bytes, rect.height());
    xferBuf->unmap();
    return true;
}

bool GrVkGpu::beginRenderPass(
        const GrVkRenderPass* rp, sk_sp<const GrVkFramebuffer> fb, const VkClearValue* colorClear,
        const GrSurface* target, const SkIRect& bounds, bool forSecondaryCB) {
    if (!this->currentCommandBuffer()) { return false; }
    SkASSERT(!fb->isExternal());
#ifdef SK_DEBUG
    uint32_t idx;
    SkASSERT(rp->colorAttachmentIndex(&idx) && 0 == idx);
    if (rp->stencilAttachmentIndex(&idx)) { SkASSERT(1 == idx); }
#endif
    VkClearValue clears[3];
    size_t stencilIdx = skia_rs_ganesh_vk_gpu_rp_stencil_clear_index(rp->hasResolveAttachment());
    clears[0].color = colorClear->color;
    clears[stencilIdx].depthStencil = {0.0f, 0};
    return this->currentCommandBuffer()->beginRenderPass(
            this, rp, std::move(fb), clears, target, bounds, forSecondaryCB);
}

void GrVkGpu::endRenderPass(GrRenderTarget* target, GrSurfaceOrigin origin, const SkIRect& bounds) {
    SkASSERT(this->currentCommandBuffer());
    this->currentCommandBuffer()->endRenderPass(this);
    this->didWriteToSurface(target, origin, &bounds);
}

bool GrVkGpu::checkVkResult(VkResult result) {
    uint32_t action = skia_rs_ganesh_vk_gpu_classify_vk_result(static_cast<int32_t>(result), fDeviceIsLost);
    switch (action) {
        case 0: return true;
        case 1:
        case 2:
            fDeviceIsLost = true;
            skgpu::InvokeDeviceLostCallback(vkInterface(), device(), fDeviceLostContext, fDeviceLostProc,
                                            vkCaps().supportsDeviceFaultInfo(), action == 2);
            return false;
        case 4: this->setOOMed(); return false;
        default: return false;
    }
}

void GrVkGpu::submitSecondaryCommandBuffer(std::unique_ptr<GrVkSecondaryCommandBuffer> buffer) {
    if (this->currentCommandBuffer()) {
        this->currentCommandBuffer()->executeCommands(this, std::move(buffer));
    }
}

void GrVkGpu::submit(GrOpsRenderPass* rp) {
    SkASSERT(fCachedOpsRenderPass.get() == rp);
    fCachedOpsRenderPass->submit();
    fCachedOpsRenderPass->reset();
}

[[nodiscard]] std::unique_ptr<GrSemaphore> GrVkGpu::makeSemaphore(bool isOwned) {
    return GrVkSemaphore::Make(this, isOwned);
}

std::unique_ptr<GrSemaphore> GrVkGpu::wrapBackendSemaphore(
        const GrBackendSemaphore& sem, GrSemaphoreWrapType wrapType, GrWrapOwnership ownership) {
    return GrVkSemaphore::MakeWrapped(this, GrBackendSemaphores::GetVkSemaphore(sem), wrapType, ownership);
}

void GrVkGpu::insertSemaphore(GrSemaphore* sem) {
    SkASSERT(sem);
    auto* r = static_cast<GrVkSemaphore*>(sem)->getResource();
    if (r->shouldSignal()) { r->ref(); fSemaphoresToSignal.push_back(r); }
}

void GrVkGpu::waitSemaphore(GrSemaphore* sem) {
    SkASSERT(sem);
    auto* r = static_cast<GrVkSemaphore*>(sem)->getResource();
    if (r->shouldWait()) { r->ref(); fSemaphoresToWaitOn.push_back(r); }
}

std::unique_ptr<GrSemaphore> GrVkGpu::prepareTextureForCrossContextUsage(GrTexture* texture) {
    SkASSERT(texture);
    set_shader_read(this, static_cast<GrVkTexture*>(texture)->textureImage());
    this->submitToGpu();
    return nullptr;
}

void GrVkGpu::addDrawable(std::unique_ptr<SkDrawable::GpuDrawHandler> drawable) {
    fDrawables.emplace_back(std::move(drawable));
}
void GrVkGpu::pipelineCompileWasRequired() { fHasNewVkPipelineCacheData = true; }
bool GrVkGpu::canDetectNewVkPipelineCacheData() const { return this->vkCaps().supportsPipelineCreationCacheControl(); }
bool GrVkGpu::hasNewVkPipelineCacheData() const { return fHasNewVkPipelineCacheData; }
void GrVkGpu::storeVkPipelineCacheData(size_t maxSize) {
    if (!this->getContext()->priv().getPersistentCache()) { return; }
    this->resourceProvider().storePipelineCacheData(maxSize);
    fHasNewVkPipelineCacheData = false;
}
