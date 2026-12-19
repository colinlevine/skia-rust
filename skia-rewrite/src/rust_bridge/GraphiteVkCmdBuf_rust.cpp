/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for VulkanCommandBuffer
// with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/BackendSemaphore.h"
#include "include/gpu/graphite/vk/VulkanGraphiteTypes.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "src/gpu/DataUtils.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/DescriptorData.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Surface_Graphite.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/gpu/graphite/vk/VulkanBuffer.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanCommandBuffer.h"
#include "src/gpu/graphite/vk/VulkanComputePipeline.h"
#include "src/gpu/graphite/vk/VulkanDescriptorSet.h"
#include "src/gpu/graphite/vk/VulkanFramebuffer.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanRenderPass.h"
#include "src/gpu/graphite/vk/VulkanSampler.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanTexture.h"
#include "src/gpu/vk/VulkanMutableTextureStatePriv.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_graphite_vk_exec.h"

#include <cstdint>
#include <type_traits>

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

struct ImageStateUpdateInfo {
    VkImageLayout fNewLayout;
    VkAccessFlags fDstAccess;
    VkPipelineStageFlags fDstStage;
    uint32_t fNewQueueFamilyIndex;
};

std::optional<ImageStateUpdateInfo> get_state_update_info(
        const skgpu::graphite::VulkanCaps& caps,
        VkImageLayout currentLayout,
        uint32_t currentQueue,
        VkImageUsageFlags usageFlags,
        const skgpu::MutableTextureState* newState) {
    FfiImageStateUpdateDecision dec{};
    skia_rs_graphite_vk_exec_decide_image_state_update(
            static_cast<uint32_t>(currentLayout), currentQueue,
            static_cast<uint32_t>(skgpu::MutableTextureStates::GetVkImageLayout(newState)),
            skgpu::MutableTextureStates::GetVkQueueFamilyIndex(newState), &dec);
    if (dec.kind == 0) { return std::nullopt; }
    VkImageLayout resolved = static_cast<VkImageLayout>(dec.new_layout);
    if (dec.kind == 1) {
        return ImageStateUpdateInfo{resolved, 0, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
                                    dec.new_queue_family_index};
    }
    return ImageStateUpdateInfo{resolved,
                                skgpu::graphite::VkImageLayoutToSrcAccessMask(resolved, usageFlags),
                                skgpu::graphite::VkImageLayoutToPipelineSrcStageFlags(resolved, caps),
                                dec.new_queue_family_index};
}

}  // namespace

namespace skgpu::graphite {

std::unique_ptr<VulkanCommandBuffer> VulkanCommandBuffer::Make(
        const VulkanSharedContext* sharedContext,
        VulkanResourceProvider* resourceProvider,
        Protected isProtected) {
    uint64_t rawPool = 0;
    void* rawCmdBuf = nullptr;
    if (!skia_rs_graphite_vk_exec_create_cmd_pool_and_buf(
                GrVkCtx(sharedContext), sharedContext->queueIndex(),
                isProtected == Protected::kYes, &rawPool, &rawCmdBuf)) {
        return nullptr;
    }
    return std::unique_ptr<VulkanCommandBuffer>(new VulkanCommandBuffer(
            u64_to_vk<VkCommandPool>(rawPool), static_cast<VkCommandBuffer>(rawCmdBuf),
            sharedContext, resourceProvider, isProtected));
}

VulkanCommandBuffer::VulkanCommandBuffer(VkCommandPool pool,
                                         VkCommandBuffer primaryCommandBuffer,
                                         const VulkanSharedContext* sharedContext,
                                         VulkanResourceProvider* resourceProvider,
                                         Protected isProtected)
        : CommandBuffer(isProtected)
        , fPool(pool)
        , fPrimaryCommandBuffer(primaryCommandBuffer)
        , fSharedContext(sharedContext)
        , fResourceProvider(resourceProvider) {
    this->begin();
}

VulkanCommandBuffer::~VulkanCommandBuffer() {
    skia_rs_graphite_vk_exec_destroy_cmd_buf_resources(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, fActive,
            vk_to_u64(fTimestampQueryPool), vk_to_u64(fOcclusionQueryPool),
            vk_to_u64(fSubmitFence), vk_to_u64(fPool));
    fActive = false;
}

bool VulkanCommandBuffer::startStatsQuery(GpuStatsFlags flags) {
    if (fHasStatsQuery) { return false; }
    uint64_t tsPool = vk_to_u64(fTimestampQueryPool), occPool = vk_to_u64(fOcclusionQueryPool);
    if (!skia_rs_graphite_vk_exec_start_stats_query(
                GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
                SkToBool(flags & GpuStatsFlags::kElapsedTime),
                SkToBool(flags & GpuStatsFlags::kOcclusionPassSamples), &tsPool, &occPool)) {
        return false;
    }
    fTimestampQueryPool = u64_to_vk<VkQueryPool>(tsPool);
    fOcclusionQueryPool = u64_to_vk<VkQueryPool>(occPool);
    fHasStatsQuery = true;
    return true;
}

void VulkanCommandBuffer::endStatsQuery(GpuStatsFlags flags) {
    skia_rs_graphite_vk_exec_end_stats_query(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            SkToBool(flags & GpuStatsFlags::kElapsedTime),
            SkToBool(flags & GpuStatsFlags::kOcclusionPassSamples),
            vk_to_u64(fTimestampQueryPool), vk_to_u64(fOcclusionQueryPool));
}

std::optional<GpuStats> VulkanCommandBuffer::gpuStats() {
    GpuStats stats;
    bool hasElapsed = false, hasOcc = false;
    uint64_t elapsed = 0, occ = 0;
    skia_rs_graphite_vk_exec_read_gpu_stats(
            GrVkCtx(fSharedContext), vk_to_u64(fTimestampQueryPool),
            vk_to_u64(fOcclusionQueryPool),
            fSharedContext->vulkanCaps().timestampValidBits(fSharedContext->queueIndex()),
            fSharedContext->vulkanCaps().timestampPeriod(),
            &hasElapsed, &elapsed, &hasOcc, &occ);
    if (hasElapsed) { stats.elapsedTime = elapsed; }
    if (hasOcc) { stats.numOcclusionPassSamples = occ; }
    return stats;
}

void VulkanCommandBuffer::onResetCommandBuffer() {
    skia_rs_graphite_vk_exec_reset_cmd_pool(GrVkCtx(fSharedContext), vk_to_u64(fPool));
    fActiveGraphicsPipeline = nullptr;
    fBindUniformBuffers = true;
    fBoundIndirectBuffer = VK_NULL_HANDLE;
    fBoundIndirectBufferOffset = 0;
    fTargetTexture = nullptr;
    fBoundStorageFallbackTexture = nullptr;
    fTextureSamplerDescSetToBind = VK_NULL_HANDLE;
    fNumTextureSamplers = 0;
    fUniformBuffersToBind.fill({});
    fCachedBlendConstant.fill(-1.0f);
    fHasStatsQuery = false;
}

bool VulkanCommandBuffer::setNewCommandBufferResources() { this->begin(); return true; }

void VulkanCommandBuffer::begin() {
    skia_rs_graphite_vk_exec_begin_cmd_buf(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            fSharedContext->caps()->useBasicDynamicState());
    fActive = true;
}

void VulkanCommandBuffer::end() {
    this->submitPipelineBarriers();
    skia_rs_graphite_vk_exec_end_cmd_buf(GrVkCtx(fSharedContext), fPrimaryCommandBuffer);
    fActive = false;
}

void VulkanCommandBuffer::addWaitSemaphores(size_t n, const BackendSemaphore* sems) {
    if (!sems) { return; }
    for (size_t i = 0; i < n; ++i) {
        auto& s = SK_UNSAFE_TODO(sems[i]);
        if (s.isValid() && s.backend() == BackendApi::kVulkan) {
            fWaitSemaphores.push_back(BackendSemaphores::GetVkSemaphore(s));
        }
    }
}

void VulkanCommandBuffer::addSignalSemaphores(size_t n, const BackendSemaphore* sems) {
    if (!sems) { return; }
    for (size_t i = 0; i < n; ++i) {
        auto& s = SK_UNSAFE_TODO(sems[i]);
        if (s.isValid() && s.backend() == BackendApi::kVulkan) {
            fSignalSemaphores.push_back(BackendSemaphores::GetVkSemaphore(s));
        }
    }
}

void VulkanCommandBuffer::prepareSurfaceForStateUpdate(SkSurface* targetSurface,
                                                       const MutableTextureState* newState) {
    auto* tex = static_cast<VulkanTexture*>(static_cast<Surface*>(targetSurface)->target().proxy()->texture());
    auto upd = get_state_update_info(
            fSharedContext->vulkanCaps(), tex->currentLayout(), tex->currentQueueFamilyIndex(),
            tex->vulkanTextureInfo().fImageUsageFlags, newState);
    if (!upd) { return; }
    this->trackResource(sk_ref_sp(tex));
    tex->setImageLayoutAndQueueIndex(
            this, upd->fNewLayout, upd->fDstAccess, upd->fDstStage, upd->fNewQueueFamilyIndex);
}

void VulkanCommandBuffer::prepareBackendTextureForStateUpdate(const BackendTexture& texture,
                                                              const MutableTextureState* newState) {
    const auto& info = TextureInfoPriv::Get<VulkanTextureInfo>(texture.info());
    VkImageLayout curLayout = BackendTextures::GetVkImageLayout(texture);
    uint32_t curQueue = BackendTextures::GetVkQueueFamilyIndex(texture);
    auto upd = get_state_update_info(
            fSharedContext->vulkanCaps(), curLayout, curQueue, info.fImageUsageFlags, newState);
    if (!upd) { return; }
    auto barrier = CreateVulkanImageMemoryBarrier(
            *fSharedContext, BackendTextures::GetVkImage(texture), info, curLayout, curQueue,
            upd->fNewLayout, upd->fDstAccess, upd->fNewQueueFamilyIndex);
    if (!barrier) { return; }
    this->addImageMemoryBarrier(
            VkImageLayoutToPipelineSrcStageFlags(curLayout, fSharedContext->vulkanCaps()),
            upd->fDstStage, false, &barrier.value());
    MutableTextureState* mts = BackendTextures::GetMutableState(texture).get();
    skgpu::MutableTextureStates::SetVkImageLayout(mts, barrier->newLayout);
    skgpu::MutableTextureStates::SetVkQueueFamilyIndex(mts, barrier->dstQueueFamilyIndex);
}

const Sampler* VulkanCommandBuffer::getSampler(
        const DrawPassCommands::BindTexturesAndSamplers* cmd, int32_t index) {
    auto desc = SK_UNSAFE_TODO(cmd->fSamplers[index]);
    if (desc.isImmutable()) {
        const VulkanSampler* imm = fActiveGraphicsPipeline->immutableSampler(index);
        if (imm) { this->trackResource(sk_ref_sp<Sampler>(imm)); }
        return imm;
    }
    return fSharedContext->globalCache()->getDynamicSampler(desc);
}

bool VulkanCommandBuffer::submit(VkQueue queue, const SubmitInfo& submitInfo, bool includeFence) {
    this->end();
    STArray<4, uint64_t> waitSems, sigSems;
    for (VkSemaphore s : fWaitSemaphores) { waitSems.push_back(vk_to_u64(s)); }
    for (VkSemaphore s : fSignalSemaphores) { sigSems.push_back(vk_to_u64(s)); }
    fWaitSemaphores.clear();
    fSignalSemaphores.clear();

    uint64_t fence = vk_to_u64(fSubmitFence);
    bool ok = skia_rs_graphite_vk_exec_submit_cmd_buf(
            GrVkCtx(fSharedContext), queue, fPrimaryCommandBuffer, &fence, includeFence,
            waitSems.data(), waitSems.size(), sigSems.data(), sigSems.size(),
            this->isProtected() == Protected::kYes,
            submitInfo.fMarkBoundary == MarkFrameBoundary::kYes,
            fSharedContext->vulkanCaps().supportsFrameBoundary(), submitInfo.fFrameID,
            fSharedContext->vulkanCaps().sleepAfterLostDeviceWait());
    fSubmitFence = u64_to_vk<VkFence>(fence);
    return ok;
}

bool VulkanCommandBuffer::isFinished() {
    SkASSERT(!fActive);
    if (VK_NULL_HANDLE == fSubmitFence) {
        return true;
    }
    int32_t err = VK_SUCCESS;
    uint8_t status = skia_rs_graphite_vk_exec_is_fence_finished(
            GrVkCtx(fSharedContext), vk_to_u64(fSubmitFence), &err);
    if (status == 0) { return true; }
    if (status == 1) { return false; }
    SK_ABORT("Error calling vkGetFenceStatus. Error: %d", err);
}

void VulkanCommandBuffer::waitUntilFinished() {
    if (VK_NULL_HANDLE == fSubmitFence) {
        return;
    }
    skia_rs_graphite_vk_exec_wait_for_fence(
            GrVkCtx(fSharedContext), vk_to_u64(fSubmitFence),
            fSharedContext->vulkanCaps().sleepAfterLostDeviceWait());
}

void VulkanCommandBuffer::pushConstants(const PushConstantInfo& info, VkPipelineLayout layout) {
    skia_rs_graphite_vk_exec_cmd_push_constants(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, vk_to_u64(layout),
            info.fShaderStageFlagBits, info.fOffset, info.fSize, info.fValues);
}

bool VulkanCommandBuffer::onAddRenderPass(const RenderPassDesc& rpDesc,
                                          const Texture* colorTexture,
                                          const Texture* resolveTexture,
                                          const Texture* depthStencilTexture,
                                          SkIPoint,
                                          SkIRect viewport,
                                          const DrawPassList& drawPasses) {
    for (const auto& drawPass : drawPasses) {
        if (!drawPass->addResourceRefs(fResourceProvider, this)) SK_UNLIKELY { return false; }
        for (const auto& tp : drawPass->sampledTextures()) {
            const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(tp->texture()))
                    ->setImageLayout(this, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                     VK_ACCESS_SHADER_READ_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT);
        }
        if (const TextureProxy* sp = drawPass->storageFallbackTexture()) {
            VkPipelineStageFlags stageFlags =
                    skia_rs_graphite_vk_exec_resolve_storage_fallback_stage_flags(
                            PipelineStageFlagsToVkPipelineStageFlags(drawPass->storageBufferStages()));
            const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(sp->texture()))
                    ->setImageLayout(this, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                     VK_ACCESS_SHADER_READ_BIT, stageFlags);
        } else if (!fSharedContext->caps()->storageBufferSupport() &&
                   SkToBool(drawPass->storageBufferStages())) {
            if (const VulkanTexture* nullTex = fResourceProvider->getOrCreateNullTexture()) {
                const_cast<VulkanTexture*>(nullTex)->setImageLayout(
                        this, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_ACCESS_SHADER_READ_BIT,
                        VK_PIPELINE_STAGE_VERTEX_SHADER_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT);
                this->trackResource(sk_ref_sp(nullTex));
            }
        }
    }
    if (fDstCopy.first) {
        const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(fDstCopy.first))
                ->setImageLayout(this, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                 VK_ACCESS_SHADER_READ_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT);
    }
    if (!this->beginRenderPass(rpDesc, viewport, colorTexture, resolveTexture, depthStencilTexture)) {
        return false;
    }
    this->performOncePerRPUpdates(
            viewport, rpDesc.fDstReadStrategy == DstReadStrategy::kReadFromInput);
    for (const auto& drawPass : drawPasses) { this->addDrawPass(drawPass.get()); }
    this->endRenderPass();
    return true;
}

void VulkanCommandBuffer::performOncePerRPUpdates(SkIRect viewport, bool bindDstAsInputAttachment) {
    UniformManager intrinsicValues{Layout::kStd140};
    CollectIntrinsicUniforms(fSharedContext->caps(), viewport, fDstReadBounds, &intrinsicValues);
    SkSpan<const char> bytes = intrinsicValues.finish();
    this->pushConstants({0, VulkanResourceProvider::kIntrinsicConstantSize,
                         VulkanResourceProvider::kIntrinsicConstantStageFlags, bytes.data()},
                        fResourceProvider->mockPipelineLayout());
    if (bindDstAsInputAttachment) {
        this->updateAndBindInputAttachment(*fTargetTexture,
                                           VulkanGraphicsPipeline::kDstAsInputDescSetIndex,
                                           fResourceProvider->mockPipelineLayout());
    }
}

bool VulkanCommandBuffer::updateAndBindInputAttachment(const VulkanTexture& texture,
                                                       const int setIdx,
                                                       VkPipelineLayout pipelineLayout) {
    STArray<1, DescriptorData> desc = {VulkanGraphicsPipeline::GetInputAttachmentDescriptor()};
    auto set = fResourceProvider->findOrCreateDescriptorSet({desc.data(), (size_t)desc.size()});
    if (!set) { return false; }
    skia_rs_graphite_vk_exec_update_and_bind_input_attachment(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, vk_to_u64(*set->descriptorSet()),
            vk_to_u64(texture.getImageView(VulkanImageView::Usage::kAttachment)->imageView()),
            vk_to_u64(pipelineLayout), static_cast<uint32_t>(setIdx));
    this->trackResource(std::move(set));
    return true;
}

bool VulkanCommandBuffer::loadMSAAFromResolve(const RenderPassDesc& rpDesc,
                                              VulkanTexture& resolveTexture,
                                              SkIRect renderArea) {
    auto loadPipe = fResourceProvider->findOrCreateLoadMSAAPipeline(rpDesc);
    if (!loadPipe) { return false; }
    this->setViewport(renderArea);
    this->setScissor(renderArea);
    this->bindGraphicsPipeline(loadPipe.get());
    fBindUniformBuffers = false;
    fBindTextureSamplers = false;
    if (!this->updateAndBindInputAttachment(
                resolveTexture, VulkanGraphicsPipeline::kLoadMsaaFromResolveInputDescSetIndex,
                fActiveGraphicsPipeline->layout())) {
        return false;
    }
    this->draw(PrimitiveType::kTriangleStrip, 0, 4);
    this->nextSubpass();
    resolveTexture.updateImageLayout(VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);
    fBindUniformBuffers = true;
    fBindTextureSamplers = true;
    return true;
}

bool VulkanCommandBuffer::beginRenderPass(const RenderPassDesc& rpDesc,
                                          SkIRect viewport,
                                          const Texture* colorTexture,
                                          const Texture* resolveTexture,
                                          const Texture* depthStencilTexture) {
    fTargetTexture = const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(colorTexture));
    auto* vkResolve = const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(resolveTexture));
    auto* vkDS = const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(depthStencilTexture));
    const bool loadMSAA = RenderPassDescWillLoadMSAAFromResolve(rpDesc);
    if (loadMSAA && (!vkResolve || !fTargetTexture || !vkResolve->supportsInputAttachmentUsage())) {
        return false;
    }

    if (fTargetTexture) {
        FfiImageLayoutTransition t{};
        skia_rs_graphite_vk_exec_color_texture_layout(
                rpDesc.fDstReadStrategy == DstReadStrategy::kReadFromInput, &t);
        fTargetTexture->setImageLayout(
                this, static_cast<VkImageLayout>(t.layout), t.access_mask, t.stage_flags);
        if (vkResolve) {
            FfiImageLayoutTransition rt{};
            skia_rs_graphite_vk_exec_resolve_texture_layout(loadMSAA, &rt);
            vkResolve->setImageLayout(
                    this, static_cast<VkImageLayout>(rt.layout), rt.access_mask, rt.stage_flags);
        }
    }
    if (vkDS) {
        FfiImageLayoutTransition dt{};
        skia_rs_graphite_vk_exec_depth_stencil_texture_layout(&dt);
        vkDS->setImageLayout(
                this, static_cast<VkImageLayout>(dt.layout), dt.access_mask, dt.stage_flags);
    }

    auto vulkanRP = fResourceProvider->findOrCreateRenderPass(rpDesc, false);
    if (!vulkanRP) { return false; }
    this->submitPipelineBarriers();
    this->trackResource(vulkanRP);

    auto fb = fResourceProvider->findOrCreateFramebuffer(
            fSharedContext, fTargetTexture, vkResolve, vkDS, rpDesc, *vulkanRP);
    if (!fb) { return false; }

    SkISize fbDims = fb->dimensions();
    SkIRect srcBounds = (loadMSAA && fSharedContext->vulkanCaps().mustLoadFullImageForMSAA())
            ? SkIRect::MakeSize(fbDims) : fRenderAreaBounds;
    FfiIRect outArea{};
    this->submitPipelineBarriers();
    skia_rs_graphite_vk_exec_begin_render_pass(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            vk_to_u64(vulkanRP->renderPass()), vk_to_u64(fb->framebuffer()),
            rpDesc.fColorAttachment.fFormat != TextureFormat::kUnsupported,
            rpDesc.fClearColor[0], rpDesc.fClearColor[1], rpDesc.fClearColor[2], rpDesc.fClearColor[3],
            rpDesc.fColorResolveAttachment.fFormat != TextureFormat::kUnsupported,
            rpDesc.fDepthStencilAttachment.fFormat != TextureFormat::kUnsupported,
            rpDesc.fClearDepth, rpDesc.fClearStencil,
            {srcBounds.fLeft, srcBounds.fTop, srcBounds.fRight, srcBounds.fBottom},
            vulkanRP->granularity().width, vulkanRP->granularity().height,
            fbDims.width(), fbDims.height(), &outArea);
    fActiveRenderPass = true;

    SkIRect renderArea = SkIRect::MakeLTRB(outArea.left, outArea.top, outArea.right, outArea.bottom);
    if (loadMSAA && !this->loadMSAAFromResolve(rpDesc, *vkResolve, renderArea)) {
        this->endRenderPass();
        return false;
    }
    this->setViewport(viewport);
    this->trackResource(std::move(fb));
    return true;
}

void VulkanCommandBuffer::endRenderPass() {
    skia_rs_graphite_vk_exec_end_render_pass(GrVkCtx(fSharedContext), fPrimaryCommandBuffer);
    fActiveRenderPass = false;
    fTargetTexture = nullptr;
    fBoundStorageFallbackTexture = nullptr;
}

void VulkanCommandBuffer::addDrawPass(DrawPass* drawPass) {
    if (fSharedContext->caps()->storageBufferSupport()) {
        this->recordBufferBindingInfo(drawPass->storageBufferInfo(), UniformSlot::kStorage);
    } else {
        const TextureProxy* proxy = drawPass->storageFallbackTexture();
        fBoundStorageFallbackTexture = proxy ? proxy->texture() : nullptr;
        fBindUniformBuffers = true;
    }
    for (auto [type, cmdPtr] : drawPass->commands()) {
        switch (type) {
            case DrawPassCommands::Type::kBindGraphicsPipeline:
                this->bindGraphicsPipeline(drawPass->getPipeline(
                        static_cast<DrawPassCommands::BindGraphicsPipeline*>(cmdPtr)->fPipelineIndex));
                break;
            case DrawPassCommands::Type::kSetBlendConstants:
                this->setBlendConstants(
                        static_cast<DrawPassCommands::SetBlendConstants*>(cmdPtr)->fBlendConstants);
                break;
            case DrawPassCommands::Type::kBindUniformBuffer: {
                auto* c = static_cast<DrawPassCommands::BindUniformBuffer*>(cmdPtr);
                this->recordBufferBindingInfo(c->fInfo, c->fSlot);
                break;
            }
            case DrawPassCommands::Type::kBindStaticDataBuffer: {
                auto* c = static_cast<DrawPassCommands::BindStaticDataBuffer*>(cmdPtr);
                this->bindInputBuffer(c->fStaticData.fBuffer, c->fStaticData.fOffset,
                                      VulkanGraphicsPipeline::kStaticDataBufferIndex);
                break;
            }
            case DrawPassCommands::Type::kBindAppendDataBuffer: {
                auto* c = static_cast<DrawPassCommands::BindAppendDataBuffer*>(cmdPtr);
                this->bindInputBuffer(c->fAppendData.fBuffer, c->fAppendData.fOffset,
                                      VulkanGraphicsPipeline::kAppendDataBufferIndex);
                break;
            }
            case DrawPassCommands::Type::kBindIndexBuffer: {
                auto* c = static_cast<DrawPassCommands::BindIndexBuffer*>(cmdPtr);
                this->bindIndexBuffer(c->fIndices.fBuffer, c->fIndices.fOffset);
                break;
            }
            case DrawPassCommands::Type::kBindIndirectBuffer: {
                auto* c = static_cast<DrawPassCommands::BindIndirectBuffer*>(cmdPtr);
                this->bindIndirectBuffer(c->fIndirect.fBuffer, c->fIndirect.fOffset);
                break;
            }
            case DrawPassCommands::Type::kBindTexturesAndSamplers:
                this->recordTextureAndSamplerDescSet(
                        drawPass, static_cast<DrawPassCommands::BindTexturesAndSamplers*>(cmdPtr));
                break;
            case DrawPassCommands::Type::kSetScissor:
                this->setScissor(static_cast<DrawPassCommands::SetScissor*>(cmdPtr)->fScissor);
                break;
            case DrawPassCommands::Type::kDraw: {
                auto* d = static_cast<DrawPassCommands::Draw*>(cmdPtr);
                this->draw(d->fType, d->fBaseVertex, d->fVertexCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexed: {
                auto* d = static_cast<DrawPassCommands::DrawIndexed*>(cmdPtr);
                this->drawIndexed(d->fType, d->fBaseIndex, d->fIndexCount, d->fBaseVertex);
                break;
            }
            case DrawPassCommands::Type::kDrawInstanced: {
                auto* d = static_cast<DrawPassCommands::DrawInstanced*>(cmdPtr);
                this->drawInstanced(d->fType, d->fBaseVertex, d->fVertexCount,
                                    d->fBaseInstance, d->fInstanceCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexedInstanced: {
                auto* d = static_cast<DrawPassCommands::DrawIndexedInstanced*>(cmdPtr);
                this->drawIndexedInstanced(d->fType, d->fBaseIndex, d->fIndexCount,
                                           d->fBaseVertex, d->fBaseInstance, d->fInstanceCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndirect:
                this->drawIndirect(static_cast<DrawPassCommands::DrawIndirect*>(cmdPtr)->fType);
                break;
            case DrawPassCommands::Type::kDrawIndexedIndirect:
                this->drawIndexedIndirect(
                        static_cast<DrawPassCommands::DrawIndexedIndirect*>(cmdPtr)->fType);
                break;
            case DrawPassCommands::Type::kAddBarrier:
                this->addBarrier(static_cast<DrawPassCommands::AddBarrier*>(cmdPtr)->fType);
                break;
        }
    }
}

void VulkanCommandBuffer::bindGraphicsPipeline(const GraphicsPipeline* graphicsPipeline) {
    const auto* prev = fActiveGraphicsPipeline;
    fActiveGraphicsPipeline = static_cast<const VulkanGraphicsPipeline*>(graphicsPipeline);
    skia_rs_graphite_vk_exec_cmd_bind_pipeline(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS,
            vk_to_u64(fActiveGraphicsPipeline->pipeline()));
    fBindUniformBuffers = true;
    fActiveGraphicsPipeline->updateDynamicState(fSharedContext, fPrimaryCommandBuffer, prev);
}

void VulkanCommandBuffer::setBlendConstants(std::array<float, 4> c) {
    if (fCachedBlendConstant != c) {
        skia_rs_graphite_vk_exec_cmd_set_blend_constants(
                GrVkCtx(fSharedContext), fPrimaryCommandBuffer, c.data());
        fCachedBlendConstant = c;
    }
}

void VulkanCommandBuffer::addBarrier(BarrierType type) {
    FfiDrawBarrierParams p{};
    if (!skia_rs_graphite_vk_exec_draw_barrier_params(
                static_cast<uint8_t>(type),
                fSharedContext->vulkanCaps().isInputAttachmentReadCoherent(), &p)) {
        return;
    }
    VkImageMemoryBarrier b = {VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, nullptr,
                              p.src_access_mask, p.dst_access_mask,
                              VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_GENERAL,
                              VK_QUEUE_FAMILY_IGNORED, VK_QUEUE_FAMILY_IGNORED,
                              fTargetTexture->vkImage(), {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
    this->addImageMemoryBarrier(p.src_stage_mask, p.dst_stage_mask, true, &b);
}

void VulkanCommandBuffer::recordBufferBindingInfo(const BindBufferInfo& info, UniformSlot slot) {
    unsigned int idx = (slot == UniformSlot::kStorage)
            ? VulkanGraphicsPipeline::kStorageBufferIndex
            : VulkanGraphicsPipeline::kCombinedUniformIndex;
    SkASSERT(slot == UniformSlot::kCombinedUniforms || slot == UniformSlot::kStorage);
    fUniformBuffersToBind[idx] = info;
    fBindUniformBuffers = true;
}

void VulkanCommandBuffer::syncDescriptorSets() {
    if (fBindUniformBuffers) { this->bindUniformBuffers(); fBindTextureSamplers = true; }
    if (fBindTextureSamplers) { this->bindTextureSamplers(); }
}

void VulkanCommandBuffer::bindUniformBuffers() {
    fBindUniformBuffers = false;
    using P = VulkanGraphicsPipeline;
    const bool hasUbo = fActiveGraphicsPipeline->hasCombinedUniforms() &&
                        fUniformBuffersToBind[P::kCombinedUniformIndex].fBuffer;
    const bool hasStorage = fActiveGraphicsPipeline->usesStorageBuffer();
    if (!hasUbo && !hasStorage) { return; }

    STArray<2, DescriptorData> descs;
    STArray<2, uint32_t> dynOffsets;
    const VulkanBuffer* vkBuf = nullptr;
    uint32_t uboSize = 0;
    if (hasUbo) {
        const auto& info = fUniformBuffersToBind[P::kCombinedUniformIndex];
        vkBuf = static_cast<const VulkanBuffer*>(info.fBuffer);
        uboSize = info.fSize;
        descs.push_back({fSharedContext->caps()->storageBufferSupport()
                                 ? DescriptorType::kStorageBufferDynamic
                                 : DescriptorType::kUniformBufferDynamic,
                         1, P::kCombinedUniformIndex,
                         PipelineStageFlags::kVertexShader | PipelineStageFlags::kFragmentShader});
        dynOffsets.push_back(info.fOffset);
    }
    if (hasStorage) {
        if (fSharedContext->caps()->storageBufferSupport()) {
            descs.push_back({DescriptorType::kStorageBufferDynamic, 1, P::kStorageBufferIndex,
                             fActiveGraphicsPipeline->storageBufferStages()});
            dynOffsets.push_back(fUniformBuffersToBind[P::kStorageBufferIndex].fOffset);
        } else {
            descs.push_back({DescriptorType::kTexture, 1, P::kStorageBufferIndex,
                             fActiveGraphicsPipeline->storageBufferStages()});
        }
    }

    sk_sp<VulkanDescriptorSet> descSet;
    if (hasStorage || !vkBuf || !(descSet = vkBuf->getCachedSingleBufferDescriptorSet(uboSize))) {
        descSet = fResourceProvider->findOrCreateDescriptorSet(descs);
        if (!descSet) { return; }
        STArray<2, FfiDescriptorWriteEntry> writes;
        for (const auto& d : descs) {
            if (d.fType == DescriptorType::kTexture) {
                const auto* vt = fBoundStorageFallbackTexture
                        ? static_cast<const VulkanTexture*>(fBoundStorageFallbackTexture)
                        : fResourceProvider->getOrCreateNullTexture();
                writes.push_back({static_cast<uint32_t>(d.fBindingIndex), d.fCount,
                                  VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, true, 0,
                                  vk_to_u64(vt->getImageView(VulkanImageView::Usage::kShaderInput)
                                                    ->imageView()),
                                  VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL});
            } else if (const auto& bi = fUniformBuffersToBind[d.fBindingIndex]; bi.fBuffer) {
                writes.push_back({static_cast<uint32_t>(d.fBindingIndex), d.fCount,
                                  static_cast<uint32_t>(DsTypeEnumToVkDs(d.fType)), false,
                                  vk_to_u64(static_cast<const VulkanBuffer*>(bi.fBuffer)->vkBuffer()),
                                  0, bi.fSize});
            }
        }
        skia_rs_graphite_vk_exec_update_desc_set(
                GrVkCtx(fSharedContext), vk_to_u64(*descSet->descriptorSet()),
                writes.data(), writes.size());
        if (!hasStorage && vkBuf) {
            const_cast<VulkanBuffer*>(vkBuf)->addCachedSingleBufferDescriptorSet(uboSize, descSet);
        }
    }
    skia_rs_graphite_vk_exec_cmd_bind_desc_set(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS,
            vk_to_u64(fActiveGraphicsPipeline->layout()), P::kUniformBufferDescSetIndex,
            vk_to_u64(*descSet->descriptorSet()), dynOffsets.data(), dynOffsets.size());
    this->trackResource(std::move(descSet));
}

void VulkanCommandBuffer::bindInputBuffer(const Buffer* buf, VkDeviceSize offset, uint32_t binding) {
    if (buf) {
        skia_rs_graphite_vk_exec_cmd_bind_vertex_buffer(
                GrVkCtx(fSharedContext), fPrimaryCommandBuffer, binding,
                vk_to_u64(static_cast<const VulkanBuffer*>(buf)->vkBuffer()), offset);
    }
}

void VulkanCommandBuffer::bindIndexBuffer(const Buffer* buf, size_t offset) {
    if (buf) {
        skia_rs_graphite_vk_exec_cmd_bind_index_buffer(
                GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
                vk_to_u64(static_cast<const VulkanBuffer*>(buf)->vkBuffer()), offset);
    }
}

void VulkanCommandBuffer::bindIndirectBuffer(const Buffer* buf, size_t offset) {
    fBoundIndirectBuffer = buf ? static_cast<const VulkanBuffer*>(buf)->vkBuffer() : VK_NULL_HANDLE;
    fBoundIndirectBufferOffset = buf ? offset : 0;
}

void VulkanCommandBuffer::recordTextureAndSamplerDescSet(
        const DrawPass*, const DrawPassCommands::BindTexturesAndSamplers* cmd) {
    auto reset = [&]() {
        fNumTextureSamplers = 0;
        fTextureSamplerDescSetToBind = VK_NULL_HANDLE;
        fBindTextureSamplers = false;
    };
    bool hasDstCopy = fActiveGraphicsPipeline->dstReadStrategy() == DstReadStrategy::kTextureCopy;
    int num = (cmd ? cmd->fNumTexSamplers : 0) + hasDstCopy;
    if (num == 0) { reset(); return; }

    sk_sp<VulkanDescriptorSet> set;
    const VulkanTexture* singleTex = nullptr;
    sk_sp<Sampler> singleSamp;
    if (num == 1) {
        singleTex = static_cast<const VulkanTexture*>(
                hasDstCopy ? fDstCopy.first : cmd->fTextures[0]->texture());
        singleSamp = sk_ref_sp<Sampler>(hasDstCopy ? fDstCopy.second : getSampler(cmd, 0));
        set = singleTex->getCachedSingleTextureDescriptorSet(singleSamp.get());
    }
    if (!set) {
        STArray<4, DescriptorData> descs;
        descs.reserve(num);
        if (cmd) {
            for (int i = 0; i < cmd->fNumTexSamplers; ++i) {
                descs.push_back({DescriptorType::kCombinedTextureSampler, 1, i,
                                 PipelineStageFlags::kFragmentShader,
                                 fActiveGraphicsPipeline->immutableSampler(i)});
            }
        }
        if (hasDstCopy) {
            descs.push_back({DescriptorType::kCombinedTextureSampler, 1, num - 1,
                             PipelineStageFlags::kFragmentShader, nullptr});
        }
        set = fResourceProvider->findOrCreateDescriptorSet({descs.data(), (size_t)descs.size()});
        if (!set) { reset(); return; }

        STArray<4, FfiDescriptorWriteEntry> writes;
        writes.reserve(num);
        auto pushTex = [&](const VulkanTexture* tex, const VulkanSampler* samp, int32_t binding) {
            writes.push_back({static_cast<uint32_t>(binding), 1,
                              VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, true,
                              samp ? vk_to_u64(samp->vkSampler()) : 0,
                              vk_to_u64(tex->getImageView(VulkanImageView::Usage::kShaderInput)
                                                ->imageView()),
                              VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL});
        };
        if (cmd) {
            for (int i = 0; i < cmd->fNumTexSamplers; ++i) {
                auto* tex = static_cast<const VulkanTexture*>(
                        SK_UNSAFE_TODO(cmd->fTextures[i]->texture()));
                if (!tex) { reset(); return; }
                const VulkanSampler* samp = nullptr;
                if (!SK_UNSAFE_TODO(cmd->fSamplers[i].isImmutable())) {
                    samp = static_cast<const VulkanSampler*>(
                            fSharedContext->globalCache()->getDynamicSampler(
                                    SK_UNSAFE_TODO(cmd->fSamplers[i])));
                    if (!samp) { reset(); return; }
                }
                pushTex(tex, samp, i);
            }
        }
        if (hasDstCopy) {
            auto* tex = static_cast<const VulkanTexture*>(fDstCopy.first);
            auto* samp = static_cast<const VulkanSampler*>(fDstCopy.second);
            if (!tex || !samp) { reset(); return; }
            pushTex(tex, samp, num - 1);
        }
        skia_rs_graphite_vk_exec_update_desc_set(
                GrVkCtx(fSharedContext), vk_to_u64(*set->descriptorSet()),
                writes.data(), writes.size());
        if (num == 1) { singleTex->addCachedSingleTextureDescriptorSet(set, singleSamp); }
    }
    fTextureSamplerDescSetToBind = *set->descriptorSet();
    fBindTextureSamplers = true;
    fNumTextureSamplers = num;
    this->trackResource(std::move(set));
}

void VulkanCommandBuffer::bindTextureSamplers() {
    fBindTextureSamplers = false;
    if (fTextureSamplerDescSetToBind != VK_NULL_HANDLE &&
        fActiveGraphicsPipeline->numFragTexturesAndSamplers() == fNumTextureSamplers) {
        skia_rs_graphite_vk_exec_cmd_bind_desc_set(
                GrVkCtx(fSharedContext), fPrimaryCommandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS,
                vk_to_u64(fActiveGraphicsPipeline->layout()),
                VulkanGraphicsPipeline::kTextureBindDescSetIndex,
                vk_to_u64(fTextureSamplerDescSetToBind), nullptr, 0);
    }
}

void VulkanCommandBuffer::setScissor(const Scissor& s) {
    this->setScissor(s.getRect(fReplayTranslation, fRenderAreaBounds));
}
void VulkanCommandBuffer::setScissor(const SkIRect& r) {
    skia_rs_graphite_vk_exec_cmd_set_scissor(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, r.x(), r.y(),
            static_cast<uint32_t>(r.width()), static_cast<uint32_t>(r.height()));
}

void VulkanCommandBuffer::draw(PrimitiveType, unsigned int baseVertex, unsigned int vertexCount) {
    this->syncDescriptorSets();
    skia_rs_graphite_vk_exec_cmd_draw(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, vertexCount, 1, baseVertex, 0);
}
void VulkanCommandBuffer::drawIndexed(PrimitiveType, unsigned int baseIndex,
                                      unsigned int indexCount, unsigned int baseVertex) {
    this->syncDescriptorSets();
    skia_rs_graphite_vk_exec_cmd_draw_indexed(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, indexCount, 1, baseIndex, baseVertex, 0);
}
void VulkanCommandBuffer::drawInstanced(PrimitiveType, unsigned int baseVertex,
                                        unsigned int vertexCount, unsigned int baseInstance,
                                        unsigned int instanceCount) {
    this->syncDescriptorSets();
    skia_rs_graphite_vk_exec_cmd_draw(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, vertexCount, instanceCount,
            baseVertex, baseInstance);
}
void VulkanCommandBuffer::drawIndexedInstanced(PrimitiveType, unsigned int baseIndex,
                                               unsigned int indexCount, unsigned int baseVertex,
                                               unsigned int baseInstance, unsigned int instanceCount) {
    this->syncDescriptorSets();
    skia_rs_graphite_vk_exec_cmd_draw_indexed(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, indexCount, instanceCount,
            baseIndex, baseVertex, baseInstance);
}
void VulkanCommandBuffer::drawIndirect(PrimitiveType) {
    this->syncDescriptorSets();
    skia_rs_graphite_vk_exec_cmd_draw_indirect(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            vk_to_u64(fBoundIndirectBuffer), fBoundIndirectBufferOffset, false);
}
void VulkanCommandBuffer::drawIndexedIndirect(PrimitiveType) {
    this->syncDescriptorSets();
    skia_rs_graphite_vk_exec_cmd_draw_indirect(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            vk_to_u64(fBoundIndirectBuffer), fBoundIndirectBufferOffset, true);
}

bool VulkanCommandBuffer::bindDispatchResources(const DispatchGroup& group,
                                                const DispatchGroup::Dispatch& dispatch) {
    if (dispatch.fBindings.empty()) { return true; }
    auto descSet = fResourceProvider->findOrCreateDescriptorSet(
            fActiveComputePipeline->descriptorData());
    if (!descSet) { return false; }

    struct Slot {
        uint32_t type = VK_DESCRIPTOR_TYPE_MAX_ENUM;
        bool hasBuf = false, hasImg = false;
        uint64_t a = 0, b = 0, c = 0;
    };
    const auto& descData = fActiveComputePipeline->descriptorData();
    STArray<8, Slot> slots;
    slots.resize(descData.size());
    for (size_t i = 0; i < descData.size(); ++i) {
        slots[i].type = static_cast<uint32_t>(fActiveComputePipeline->bindingType(i));
    }
    for (const ResourceBinding& rb : dispatch.fBindings) {
        Slot& s = slots[rb.fIndex];
        if (const auto* buf = std::get_if<BindBufferInfo>(&rb.fResource)) {
            if (!buf->fBuffer) { return false; }
            auto* vb = static_cast<const VulkanBuffer*>(buf->fBuffer);
            s.hasBuf = true; s.a = vk_to_u64(vb->vkBuffer()); s.b = buf->fOffset; s.c = buf->fSize;
            vb->setBufferAccess(this, fActiveComputePipeline->bufferAccessFlags(rb.fIndex),
                                VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT);
        } else if (const auto* ti = std::get_if<TextureIndex>(&rb.fResource)) {
            auto* vt = static_cast<const VulkanTexture*>(group.getTexture(ti->fValue));
            FfiImageLayoutTransition t{};
            skia_rs_graphite_vk_exec_compute_dispatch_texture_transition(s.type, &t);
            const_cast<VulkanTexture*>(vt)->setImageLayout(
                    this, static_cast<VkImageLayout>(t.layout), t.access_mask, t.stage_flags);
            s.hasImg = true;
            s.b = vk_to_u64(vt->getImageView(VulkanImageView::Usage::kShaderInput)->imageView());
            s.c = t.layout;
        } else if (const auto* si = std::get_if<SamplerIndex>(&rb.fResource)) {
            auto* vs = static_cast<const VulkanSampler*>(group.getSampler(si->fValue));
            s.hasImg = true;
            s.a = vk_to_u64(vs->vkSampler());
        }
    }
    STArray<8, FfiDescriptorWriteEntry> writes;
    for (int i = 0; i < slots.size(); ++i) {
        if (slots[i].hasBuf || slots[i].hasImg) {
            writes.push_back({static_cast<uint32_t>(descData[i].fBindingIndex), 1,
                              slots[i].type, slots[i].hasImg, slots[i].a, slots[i].b, slots[i].c});
        }
    }
    skia_rs_graphite_vk_exec_update_desc_set(
            GrVkCtx(fSharedContext), vk_to_u64(*descSet->descriptorSet()),
            writes.data(), writes.size());
    skia_rs_graphite_vk_exec_cmd_bind_desc_set(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, VK_PIPELINE_BIND_POINT_COMPUTE,
            vk_to_u64(fActiveComputePipeline->vkPipelineLayout()), 0,
            vk_to_u64(*descSet->descriptorSet()), nullptr, 0);
    this->trackResource(std::move(descSet));
    return true;
}

bool VulkanCommandBuffer::onAddComputePass(DispatchGroupSpan groups) {
    for (const auto& group : groups) {
        group->addResourceRefs(this);
        for (const auto& dispatch : group->dispatches()) {
            const ComputePipeline* pipe = group->getPipeline(dispatch.fPipelineIndex);
            if (!pipe) { fActiveComputePipeline = nullptr; return false; }
            auto* vkPipe = static_cast<const VulkanComputePipeline*>(pipe);
            if (fActiveComputePipeline != vkPipe) {
                fActiveComputePipeline = vkPipe;
                skia_rs_graphite_vk_exec_cmd_bind_pipeline(
                        GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
                        VK_PIPELINE_BIND_POINT_COMPUTE, vk_to_u64(vkPipe->vkPipeline()));
            }
            if (!this->bindDispatchResources(*group, dispatch)) {
                fActiveComputePipeline = nullptr;
                return false;
            }
            if (const auto* ind = std::get_if<BindBufferInfo>(&dispatch.fGlobalSizeOrIndirect)) {
                static_cast<const VulkanBuffer*>(ind->fBuffer)->setBufferAccess(
                        this, VK_ACCESS_INDIRECT_COMMAND_READ_BIT,
                        VK_PIPELINE_STAGE_DRAW_INDIRECT_BIT);
            }
            this->submitPipelineBarriers();
            if (const auto* gs = std::get_if<WorkgroupSize>(&dispatch.fGlobalSizeOrIndirect)) {
                skia_rs_graphite_vk_exec_cmd_dispatch(
                        GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
                        gs->fWidth, gs->fHeight, gs->fDepth);
            } else {
                const auto& ind = *std::get_if<BindBufferInfo>(&dispatch.fGlobalSizeOrIndirect);
                skia_rs_graphite_vk_exec_cmd_dispatch_indirect(
                        GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
                        vk_to_u64(static_cast<const VulkanBuffer*>(ind.fBuffer)->vkBuffer()),
                        ind.fOffset);
            }
        }
    }
    fActiveComputePipeline = nullptr;
    return true;
}

bool VulkanCommandBuffer::onCopyBufferToBuffer(const Buffer* src, size_t srcOff,
                                               const Buffer* dst, size_t dstOff, size_t size) {
    auto* s = static_cast<const VulkanBuffer*>(src);
    auto* d = static_cast<const VulkanBuffer*>(dst);
    s->setBufferAccess(this, VK_ACCESS_TRANSFER_READ_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    d->setBufferAccess(this, VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    this->submitPipelineBarriers();
    skia_rs_graphite_vk_exec_cmd_copy_buffer(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            vk_to_u64(s->vkBuffer()), vk_to_u64(d->vkBuffer()), srcOff, dstOff, size);
    uint32_t acc = 0, stg = 0;
    if (!skia_rs_graphite_vk_exec_post_copy_buffer_access(
                d->bufferUsageFlags(), d->bufferUsedForCpuRead(), &acc, &stg)) {
        return false;
    }
    d->setBufferAccess(this, acc, stg);
    return true;
}

bool VulkanCommandBuffer::onCopyTextureToBuffer(const Texture* texture, SkIRect srcRect,
                                                const Buffer* buffer, size_t bufferOffset,
                                                size_t bufferRowBytes) {
    auto* srcTex = static_cast<const VulkanTexture*>(texture);
    auto* dstBuf = static_cast<const VulkanBuffer*>(buffer);
    const_cast<VulkanTexture*>(srcTex)->setImageLayout(
            this, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            VK_ACCESS_TRANSFER_READ_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    dstBuf->setBufferAccess(this, VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    this->submitPipelineBarriers();
    skia_rs_graphite_vk_exec_cmd_copy_image_to_buffer(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            vk_to_u64(srcTex->vkImage()), vk_to_u64(dstBuf->vkBuffer()),
            bufferOffset, bufferRowBytes,
            TextureFormatBytesPerBlock(TextureInfoPriv::ViewFormat(srcTex->textureInfo())),
            srcRect.left(), srcRect.top(), srcRect.width(), srcRect.height());
    return true;
}

bool VulkanCommandBuffer::onCopyBufferToTexture(const Buffer* buffer, const Texture* texture,
                                                const BufferTextureCopyData* copyData, int count) {
    auto* srcBuf = static_cast<const VulkanBuffer*>(buffer);
    auto* dstTex = static_cast<const VulkanTexture*>(texture);
    TextureFormat fmt = TextureInfoPriv::ViewFormat(dstTex->textureInfo());
    STArray<4, FfiBufferTextureCopyRegion> regions;
    regions.reserve(count);
    for (int i = 0; i < count; ++i) {
        const auto& c = SK_UNSAFE_TODO(copyData[i]);
        regions.push_back({c.fBufferOffset, c.fBufferRowBytes, c.fMipLevel,
                           c.fRect.left(), c.fRect.top(),
                           static_cast<uint32_t>(c.fRect.width()),
                           static_cast<uint32_t>(c.fRect.height())});
    }
    const_cast<VulkanTexture*>(dstTex)->setImageLayout(
            this, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
            VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    this->submitPipelineBarriers();
    skia_rs_graphite_vk_exec_cmd_copy_buffer_to_image(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            vk_to_u64(srcBuf->vkBuffer()), vk_to_u64(dstTex->vkImage()),
            regions.data(), regions.size(), TextureFormatBytesPerBlock(fmt),
            CompressedDimensions(TextureFormatCompressionType(fmt), {1, 1}).fWidth);
    return true;
}

bool VulkanCommandBuffer::onCopyTextureToTexture(const Texture* src, SkIRect srcRect,
                                                 const Texture* dst, SkIPoint dstPoint, int mip) {
    auto* s = static_cast<const VulkanTexture*>(src);
    auto* d = static_cast<const VulkanTexture*>(dst);
    const_cast<VulkanTexture*>(s)->setImageLayout(
            this, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            VK_ACCESS_TRANSFER_READ_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    const_cast<VulkanTexture*>(d)->setImageLayout(
            this, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
            VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    this->submitPipelineBarriers();
    skia_rs_graphite_vk_exec_cmd_copy_image(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            vk_to_u64(s->vkImage()), vk_to_u64(d->vkImage()),
            srcRect.fLeft, srcRect.fTop, dstPoint.fX, dstPoint.fY,
            srcRect.width(), srcRect.height(), static_cast<uint32_t>(mip));
    return true;
}

bool VulkanCommandBuffer::onSynchronizeBufferToCpu(const Buffer* buffer, bool* outDidWork) {
    static_cast<const VulkanBuffer*>(buffer)->setBufferAccess(
            this, VK_ACCESS_HOST_READ_BIT, VK_PIPELINE_STAGE_HOST_BIT);
    *outDidWork = true;
    return true;
}

bool VulkanCommandBuffer::onClearBuffer(const Buffer* buffer, size_t offset, size_t size) {
    auto* vb = static_cast<const VulkanBuffer*>(buffer);
    if (skia_rs_graphite_vk_exec_decide_clear_buffer(
                offset, size, vb->size(), vb->bufferUsageFlags()) == 0) {
        return true;
    }
    vb->setBufferAccess(this, VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    this->submitPipelineBarriers();
    skia_rs_graphite_vk_exec_cmd_fill_buffer(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer, vk_to_u64(vb->vkBuffer()), offset, size);
    return true;
}

void VulkanCommandBuffer::addBufferMemoryBarrier(VkPipelineStageFlags srcStage,
                                                 VkPipelineStageFlags dstStage,
                                                 VkBufferMemoryBarrier* barrier) {
    this->pipelineBarrier(srcStage, dstStage, false, kBufferMemory_BarrierType, barrier);
}

void VulkanCommandBuffer::addImageMemoryBarrier(VkPipelineStageFlags srcStage,
                                                VkPipelineStageFlags dstStage,
                                                bool byRegion,
                                                VkImageMemoryBarrier* barrier) {
    this->pipelineBarrier(srcStage, dstStage, byRegion, kImageMemory_BarrierType, barrier);
}

void VulkanCommandBuffer::pipelineBarrier(VkPipelineStageFlags srcStage,
                                          VkPipelineStageFlags dstStage,
                                          bool byRegion,
                                          PipelineBarrierType barrierType,
                                          void* barrier) {
    if (barrierType == kBufferMemory_BarrierType) {
        fBufferBarriers.push_back(*static_cast<const VkBufferMemoryBarrier*>(barrier));
    } else {
        auto* bp = static_cast<const VkImageMemoryBarrier*>(barrier);
        for (int i = 0; i < fImageBarriers.size(); ++i) {
            if (bp->image == fImageBarriers[i].image &&
                skia_rs_graphite_vk_exec_image_barrier_mip_overlap(
                        bp->subresourceRange.baseMipLevel, bp->subresourceRange.levelCount,
                        fImageBarriers[i].subresourceRange.baseMipLevel,
                        fImageBarriers[i].subresourceRange.levelCount)) {
                this->submitPipelineBarriers();
                break;
            }
        }
        fImageBarriers.push_back(*bp);
    }
    fBarriersByRegion |= byRegion;
    fSrcStageMask |= srcStage;
    fDstStageMask |= dstStage;
    if (fActiveRenderPass) { this->submitPipelineBarriers(true); }
}

void VulkanCommandBuffer::submitPipelineBarriers(bool) {
    if (!fBufferBarriers.empty() || !fImageBarriers.empty()) {
        skia_rs_graphite_vk_exec_cmd_pipeline_barrier(
                GrVkCtx(fSharedContext), fPrimaryCommandBuffer, fSrcStageMask, fDstStageMask,
                fBarriersByRegion, fBufferBarriers.begin(), fBufferBarriers.size(),
                fImageBarriers.begin(), fImageBarriers.size());
        fBufferBarriers.clear();
        fImageBarriers.clear();
        fBarriersByRegion = false;
        fSrcStageMask = 0;
        fDstStageMask = 0;
    }
}

void VulkanCommandBuffer::nextSubpass() {
    skia_rs_graphite_vk_exec_next_subpass(GrVkCtx(fSharedContext), fPrimaryCommandBuffer);
}

void VulkanCommandBuffer::setViewport(SkIRect v) {
    skia_rs_graphite_vk_exec_cmd_set_viewport(
            GrVkCtx(fSharedContext), fPrimaryCommandBuffer,
            (float)v.fLeft, (float)v.fTop, (float)v.width(), (float)v.height());
}

}  // namespace skgpu::graphite
