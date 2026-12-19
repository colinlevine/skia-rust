/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-ganesh-vk-gpu` (CommandBuffer, CommandPool, OpsRenderPass)
// with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/core/SkDrawable.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/vk/GrBackendDrawableInfo.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawIndirectCommand.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrScissorState.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/vk/GrVkBuffer.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkCommandBuffer.h"
#include "src/gpu/ganesh/vk/GrVkCommandPool.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorSet.h"
#include "src/gpu/ganesh/vk/GrVkFramebuffer.h"
#include "src/gpu/ganesh/vk/GrVkGpu.h"
#include "src/gpu/ganesh/vk/GrVkImage.h"
#include "src/gpu/ganesh/vk/GrVkOpsRenderPass.h"
#include "src/gpu/ganesh/vk/GrVkPipeline.h"
#include "src/gpu/ganesh/vk/GrVkPipelineState.h"
#include "src/gpu/ganesh/vk/GrVkRenderPass.h"
#include "src/gpu/ganesh/vk/GrVkRenderTarget.h"
#include "src/gpu/ganesh/vk/GrVkResourceProvider.h"
#include "src/gpu/ganesh/vk/GrVkTexture.h"
#include "src/gpu/ganesh/vk/GrVkUtil.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_core.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_gpu.h"

#include <array>
#include <cstdint>
#include <cstring>
#include <memory>
#include <type_traits>
#include <utility>

class GrGpu;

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
inline SkIRect from_ffi_irect(const SkiaRsVkIRect& r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#ifndef SKIA_RS_U_VkRect2D_anonymous_to_vk_rect2d_const_VkRect2DDa_c6138d
#define SKIA_RS_U_VkRect2D_anonymous_to_vk_rect2d_const_VkRect2DDa_c6138d
inline VkRect2D to_vk_rect2d(const VkRect2DData& r) { return {{r.offset_x, r.offset_y}, {r.extent_width, r.extent_height}}; }
#endif

inline VkClearRect make_clear_rect(GrSurfaceOrigin origin, int w, int h, const GrScissorState& scissor) {
    return {to_vk_rect2d(skia_rs_ganesh_vk_gpu_ops_compute_clear_rect(
                    static_cast<int32_t>(origin), w, h, scissor.enabled(),
                    scissor.enabled() ? to_ffi_irect(scissor.rect()) : SkiaRsVkIRect{0, 0, 0, 0})),
            0, 1};
}

// ISO-C++ pointer-to-member access to GrVkCommandBuffer's protected cached state for batched
// per-draw FFI execution without modifying GrVkCommandBuffer.h.
struct CmdBufferAccess : GrVkCommandBuffer {
    static constexpr VkCommandBuffer GrVkCommandBuffer::* kCmdBuffer = &CmdBufferAccess::fCmdBuffer;
    static constexpr VkViewport GrVkCommandBuffer::* kCachedViewport = &CmdBufferAccess::fCachedViewport;
    static constexpr VkRect2D GrVkCommandBuffer::* kCachedScissor = &CmdBufferAccess::fCachedScissor;
    static constexpr float (GrVkCommandBuffer::* kCachedBlendConstant)[4] =
            &CmdBufferAccess::fCachedBlendConstant;
    static constexpr VkBuffer (GrVkCommandBuffer::* kBoundInputBuffers)[kMaxInputBuffers] =
            &CmdBufferAccess::fBoundInputBuffers;
    static constexpr VkBuffer GrVkCommandBuffer::* kBoundIndexBuffer = &CmdBufferAccess::fBoundIndexBuffer;
    static constexpr bool GrVkCommandBuffer::* kIsActive = &CmdBufferAccess::fIsActive;
};

}  // namespace

// ============================================================================
// 1. GrVkCommandBuffer (`src/gpu/ganesh/vk/GrVkCommandBuffer.cpp`)
// ============================================================================

void GrVkCommandBuffer::invalidateState() {
    for (auto& b : fBoundInputBuffers) {
        b = VK_NULL_HANDLE;
    }
    fBoundIndexBuffer = VK_NULL_HANDLE;
    skia_rs_ganesh_vk_gpu_cmd_invalidate_state(&fCachedViewport, &fCachedScissor, fCachedBlendConstant);
}

void GrVkCommandBuffer::freeGPUData(const GrGpu* gpu, VkCommandPool cmdPool) const {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(!fIsActive && fTrackedResources.empty() && fTrackedRecycledResources.empty() &&
             fTrackedGpuBuffers.empty() && fTrackedGpuSurfaces.empty() &&
             cmdPool != VK_NULL_HANDLE && !this->isWrapped());
    const auto* vkGpu = static_cast<const GrVkGpu*>(gpu);
    skia_rs_ganesh_vk_gpu_cmd_free_buffer(VkCtx(vkGpu), vk_to_u64(cmdPool), fCmdBuffer);
    this->onFreeGPUData(vkGpu);
}

void GrVkCommandBuffer::releaseResources() {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(!fIsActive || this->isWrapped());
    fTrackedResources.clear();
    fTrackedRecycledResources.clear();
    fTrackedGpuBuffers.clear();
    fTrackedGpuSurfaces.clear();
    this->invalidateState();
    this->onReleaseResources();
}

void GrVkCommandBuffer::pipelineBarrier(
        const GrVkGpu* gpu, const GrManagedResource* resource, VkPipelineStageFlags srcStageMask,
        VkPipelineStageFlags dstStageMask, bool byRegion, BarrierType barrierType, void* barrier) {
    SkASSERT(!this->isWrapped() && fIsActive);
#ifdef SK_DEBUG
    bool isValidSubpassBarrier = false;
    if (barrierType == kImageMemory_BarrierType) {
        auto* ib = static_cast<VkImageMemoryBarrier*>(barrier);
        isValidSubpassBarrier = skia_rs_ganesh_vk_gpu_cmd_is_valid_subpass_barrier(
                true, static_cast<uint32_t>(ib->oldLayout), static_cast<uint32_t>(ib->newLayout),
                ib->srcQueueFamilyIndex, ib->dstQueueFamilyIndex, byRegion);
    }
    SkASSERT(!fActiveRenderPass || isValidSubpassBarrier);
#endif
    if (barrierType == kBufferMemory_BarrierType) {
        fBufferBarriers.push_back(*static_cast<VkBufferMemoryBarrier*>(barrier));
    } else {
        SkASSERT(barrierType == kImageMemory_BarrierType);
        const auto* bp = static_cast<VkImageMemoryBarrier*>(barrier);
        if (!fImageBarriers.empty()) {
#ifdef SK_DEBUG
            for (const VkImageMemoryBarrier& cur : fImageBarriers) {
                if (bp->image == cur.image) {
                    SkASSERT(bp->subresourceRange.aspectMask == cur.subresourceRange.aspectMask &&
                             bp->subresourceRange.baseArrayLayer == cur.subresourceRange.baseArrayLayer &&
                             bp->subresourceRange.layerCount == cur.subresourceRange.layerCount);
                }
            }
#endif
            if (skia_rs_ganesh_vk_gpu_cmd_image_barrier_overlaps_raw(
                        fImageBarriers.begin(), static_cast<size_t>(fImageBarriers.size()), bp)) {
                this->submitPipelineBarriers(gpu);
            }
        }
        fImageBarriers.push_back(*bp);
    }
    fBarriersByRegion |= byRegion;
    fSrcStageMask |= srcStageMask;
    fDstStageMask |= dstStageMask;
    fHasWork = true;
    if (resource) {
        this->addResource(resource);
    }
    if (fActiveRenderPass) {
        this->submitPipelineBarriers(gpu, true);
    }
}

void GrVkCommandBuffer::submitPipelineBarriers(const GrVkGpu* gpu, bool forSelfDependency) {
    SkASSERT(fIsActive);
    if (!fBufferBarriers.empty() || !fImageBarriers.empty()) {
        SkASSERT((!fActiveRenderPass || forSelfDependency) && !this->isWrapped() &&
                 fSrcStageMask && fDstStageMask);
        if (!fBufferBarriers.empty() && fBufferBarriers.begin() == nullptr) {
            fBufferBarriers.clear();
        }
        if (!fImageBarriers.empty() && fImageBarriers.begin() == nullptr) {
            fImageBarriers.clear();
        }
        skia_rs_ganesh_vk_gpu_cmd_pipeline_barrier(
                VkCtx(gpu), fCmdBuffer, fSrcStageMask, fDstStageMask, fBarriersByRegion,
                fBufferBarriers.begin(), static_cast<uint32_t>(fBufferBarriers.size()),
                fImageBarriers.begin(), static_cast<uint32_t>(fImageBarriers.size()));
        fBufferBarriers.clear();
        fImageBarriers.clear();
        fBarriersByRegion = false;
        fSrcStageMask = fDstStageMask = 0;
    }
    SkASSERT(fBufferBarriers.empty() && fImageBarriers.empty() && !fBarriersByRegion &&
             !fSrcStageMask && !fDstStageMask);
}

void GrVkCommandBuffer::bindInputBuffer(GrVkGpu* gpu, uint32_t binding, sk_sp<const GrBuffer> buffer) {
    VkBuffer vkBuf = static_cast<const GrVkBuffer*>(buffer.get())->vkBuffer();
    SkASSERT(VK_NULL_HANDLE != vkBuf && binding < kMaxInputBuffers);
    if (vkBuf != fBoundInputBuffers[binding]) {
        skia_rs_ganesh_vk_gpu_cmd_bind_vertex_buffer(VkCtx(gpu), fCmdBuffer, binding, vk_to_u64(vkBuf));
        fBoundInputBuffers[binding] = vkBuf;
        this->addGrBuffer(std::move(buffer));
    }
}

void GrVkCommandBuffer::bindIndexBuffer(GrVkGpu* gpu, sk_sp<const GrBuffer> buffer) {
    VkBuffer vkBuf = static_cast<const GrVkBuffer*>(buffer.get())->vkBuffer();
    SkASSERT(VK_NULL_HANDLE != vkBuf);
    if (vkBuf != fBoundIndexBuffer) {
        skia_rs_ganesh_vk_gpu_cmd_bind_index_buffer(VkCtx(gpu), fCmdBuffer, vk_to_u64(vkBuf));
        fBoundIndexBuffer = vkBuf;
        this->addGrBuffer(std::move(buffer));
    }
}

void GrVkCommandBuffer::clearAttachments(
        const GrVkGpu* gpu, int numAttachments, const VkClearAttachment* attachments,
        int numRects, const VkClearRect* clearRects) {
    SkASSERT(fIsActive && fActiveRenderPass && numAttachments > 0 && numRects > 0);
    this->addingWork(gpu);
#ifdef SK_DEBUG
    for (int i = 0; i < numAttachments; ++i) {
        if (attachments[i].aspectMask == VK_IMAGE_ASPECT_COLOR_BIT) {
            uint32_t idx;
            SkAssertResult(fActiveRenderPass->colorAttachmentIndex(&idx));
            SkASSERT(idx == attachments[i].colorAttachment);
        }
    }
#endif
    skia_rs_ganesh_vk_gpu_cmd_clear_attachments(
            VkCtx(gpu), fCmdBuffer, numAttachments, attachments, numRects, clearRects);
    if (gpu->vkCaps().mustInvalidatePrimaryCmdBufferStateAfterClearAttachments()) {
        this->invalidateState();
    }
}

void GrVkCommandBuffer::bindDescriptorSets(
        const GrVkGpu* gpu, VkPipelineLayout layout, uint32_t firstSet, uint32_t setCount,
        const VkDescriptorSet* descriptorSets, uint32_t dynOffsetCount, const uint32_t* dynOffsets) {
    SkASSERT(fIsActive);
    skia_rs_ganesh_vk_gpu_cmd_bind_descriptor_sets(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(layout), firstSet, setCount,
            descriptorSets, dynOffsetCount, dynOffsets);
}

void GrVkCommandBuffer::bindPipeline(const GrVkGpu* gpu, sk_sp<const GrVkPipeline> pipeline) {
    SkASSERT(fIsActive);
    skia_rs_ganesh_vk_gpu_cmd_bind_pipeline(VkCtx(gpu), fCmdBuffer, vk_to_u64(pipeline->pipeline()));
    this->addResource(std::move(pipeline));
}

void GrVkCommandBuffer::pushConstants(
        const GrVkGpu* gpu, VkPipelineLayout layout, VkShaderStageFlags stageFlags,
        uint32_t offset, uint32_t size, const void* values) {
    SkASSERT(fIsActive && skia_rs_ganesh_vk_gpu_cmd_validate_push_constants(offset, size));
    skia_rs_ganesh_vk_gpu_cmd_push_constants(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(layout), stageFlags, offset, size, values);
}

void GrVkCommandBuffer::drawIndexed(
        const GrVkGpu* gpu, uint32_t indexCount, uint32_t instanceCount,
        uint32_t firstIndex, int32_t vertexOffset, uint32_t firstInstance) {
    SkASSERT(fIsActive && fActiveRenderPass);
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_draw_indexed(
            VkCtx(gpu), fCmdBuffer, indexCount, instanceCount, firstIndex, vertexOffset, firstInstance);
}

void GrVkCommandBuffer::draw(
        const GrVkGpu* gpu, uint32_t vertexCount, uint32_t instanceCount,
        uint32_t firstVertex, uint32_t firstInstance) {
    SkASSERT(fIsActive && fActiveRenderPass);
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_draw(
            VkCtx(gpu), fCmdBuffer, vertexCount, instanceCount, firstVertex, firstInstance);
}

void GrVkCommandBuffer::drawIndirect(
        const GrVkGpu* gpu, sk_sp<const GrBuffer> indirectBuffer, VkDeviceSize offset,
        uint32_t drawCount, uint32_t stride) {
    SkASSERT(fIsActive && fActiveRenderPass && !indirectBuffer->isCpuBuffer());
    this->addingWork(gpu);
    VkBuffer vkBuf = static_cast<const GrVkBuffer*>(indirectBuffer.get())->vkBuffer();
    skia_rs_ganesh_vk_gpu_cmd_draw_indirect(VkCtx(gpu), fCmdBuffer, vk_to_u64(vkBuf), offset, drawCount, stride, false);
    this->addGrBuffer(std::move(indirectBuffer));
}

void GrVkCommandBuffer::drawIndexedIndirect(
        const GrVkGpu* gpu, sk_sp<const GrBuffer> indirectBuffer, VkDeviceSize offset,
        uint32_t drawCount, uint32_t stride) {
    SkASSERT(fIsActive && fActiveRenderPass && !indirectBuffer->isCpuBuffer());
    this->addingWork(gpu);
    VkBuffer vkBuf = static_cast<const GrVkBuffer*>(indirectBuffer.get())->vkBuffer();
    skia_rs_ganesh_vk_gpu_cmd_draw_indirect(VkCtx(gpu), fCmdBuffer, vk_to_u64(vkBuf), offset, drawCount, stride, true);
    this->addGrBuffer(std::move(indirectBuffer));
}

void GrVkCommandBuffer::setViewport(
        const GrVkGpu* gpu, uint32_t firstViewport, uint32_t viewportCount, const VkViewport* viewports) {
    SkASSERT(fIsActive && 1 == viewportCount);
    skia_rs_ganesh_vk_gpu_cmd_set_viewport(
            VkCtx(gpu), fCmdBuffer, firstViewport, viewportCount, viewports, &fCachedViewport);
}

void GrVkCommandBuffer::setScissor(
        const GrVkGpu* gpu, uint32_t firstScissor, uint32_t scissorCount, const VkRect2D* scissors) {
    SkASSERT(fIsActive && 1 == scissorCount);
    skia_rs_ganesh_vk_gpu_cmd_set_scissor(
            VkCtx(gpu), fCmdBuffer, firstScissor, scissorCount, scissors, &fCachedScissor);
}

void GrVkCommandBuffer::setBlendConstants(const GrVkGpu* gpu, const float blendConstants[4]) {
    SkASSERT(fIsActive);
    skia_rs_ganesh_vk_gpu_cmd_set_blend_constants(VkCtx(gpu), fCmdBuffer, blendConstants, fCachedBlendConstant);
}

void GrVkCommandBuffer::addingWork(const GrVkGpu* gpu) {
    this->submitPipelineBarriers(gpu);
    fHasWork = true;
}

GrVkPrimaryCommandBuffer::~GrVkPrimaryCommandBuffer() { SkASSERT(!fActiveRenderPass); }

GrVkPrimaryCommandBuffer* GrVkPrimaryCommandBuffer::Create(GrVkGpu* gpu, VkCommandPool cmdPool) {
    void* cbRaw = nullptr;
    return skia_rs_ganesh_vk_gpu_cmd_allocate_buffer(VkCtx(gpu), vk_to_u64(cmdPool), false, &cbRaw)
                   ? new GrVkPrimaryCommandBuffer(static_cast<VkCommandBuffer>(cbRaw))
                   : nullptr;
}

void GrVkPrimaryCommandBuffer::begin(GrVkGpu* gpu) {
    SkASSERT(!fIsActive);
    skia_rs_ganesh_vk_gpu_cmd_begin_primary(VkCtx(gpu), fCmdBuffer);
    fIsActive = true;
}

void GrVkPrimaryCommandBuffer::end(GrVkGpu* gpu, bool abandoningBuffer) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    if (!abandoningBuffer) {
        this->submitPipelineBarriers(gpu);
        skia_rs_ganesh_vk_gpu_cmd_end(VkCtx(gpu), fCmdBuffer);
    }
    this->invalidateState();
    fIsActive = false;
    fHasWork = false;
}

bool GrVkPrimaryCommandBuffer::beginRenderPass(
        GrVkGpu* gpu, const GrVkRenderPass* renderPass, sk_sp<const GrVkFramebuffer> framebuffer,
        const VkClearValue clearValues[], const GrSurface* target, const SkIRect& bounds,
        bool forSecondaryCB) {
    SkASSERT(fIsActive && !fActiveRenderPass && framebuffer);
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_begin_render_pass(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(renderPass->vkRenderPass()),
            vk_to_u64(framebuffer->framebuffer()), to_ffi_irect(bounds),
            renderPass->clearValueCount(), clearValues, forSecondaryCB);
    fActiveRenderPass = renderPass;
    this->addResource(renderPass);
    this->addResource(std::move(framebuffer));
    this->addGrSurface(sk_ref_sp(target));
    return true;
}

void GrVkPrimaryCommandBuffer::endRenderPass(const GrVkGpu* gpu) {
    SkASSERT(fIsActive && fActiveRenderPass);
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_end_render_pass(VkCtx(gpu), fCmdBuffer);
    fActiveRenderPass = nullptr;
}

void GrVkPrimaryCommandBuffer::nexSubpass(GrVkGpu* gpu, bool forSecondaryCB) {
    SkASSERT(fIsActive && fActiveRenderPass);
    skia_rs_ganesh_vk_gpu_cmd_next_subpass(VkCtx(gpu), fCmdBuffer, forSecondaryCB);
}

void GrVkPrimaryCommandBuffer::executeCommands(
        const GrVkGpu* gpu, std::unique_ptr<GrVkSecondaryCommandBuffer> buffer) {
    SkASSERT(fIsActive && !buffer->fIsActive && fActiveRenderPass &&
             fActiveRenderPass->isCompatible(*buffer->fActiveRenderPass));
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_execute_commands(VkCtx(gpu), fCmdBuffer, buffer->fCmdBuffer);
    fSecondaryCommandBuffers.push_back(std::move(buffer));
    this->invalidateState();
}

bool GrVkPrimaryCommandBuffer::submitToQueue(
        GrVkGpu* gpu, VkQueue queue, TArray<GrVkSemaphore::Resource*>& signalSemaphores,
        TArray<GrVkSemaphore::Resource*>& waitSemaphores, const GrSubmitInfo& submitInfo) {
    SkASSERT(!fIsActive);
    TArray<VkSemaphore> vkSig(signalSemaphores.size()), vkWait(waitSemaphores.size());
    for (auto* s : signalSemaphores) {
        if (s->shouldSignal()) {
            this->addResource(s);
            vkSig.push_back(s->semaphore());
        }
    }
    for (auto* w : waitSemaphores) {
        if (w->shouldWait()) {
            this->addResource(w);
            vkWait.push_back(w->semaphore());
        }
    }

    uint64_t fenceRaw = vk_to_u64(fSubmitFence);
    bool ok = skia_rs_ganesh_vk_gpu_cmd_submit_to_queue(
            VkCtx(gpu), queue, fCmdBuffer, &fenceRaw,
            vkWait.begin(), static_cast<uint32_t>(vkWait.size()),
            vkSig.begin(), static_cast<uint32_t>(vkSig.size()),
            gpu->protectedContext(), submitInfo.fMarkBoundary == GrMarkFrameBoundary::kYes,
            gpu->vkCaps().supportsFrameBoundary(), submitInfo.fFrameID,
            gpu->vkCaps().sleepAfterLostDeviceWait());
    fSubmitFence = u64_to_vk<VkFence>(fenceRaw);

    if (ok && (!signalSemaphores.empty() || !waitSemaphores.empty())) {
        for (auto* s : signalSemaphores) { s->markAsSignaled(); }
        for (auto* w : waitSemaphores) { w->markAsWaited(); }
    }
    return ok;
}

bool GrVkPrimaryCommandBuffer::forceSync(GrVkGpu* gpu) {
    if (fSubmitFence == VK_NULL_HANDLE) {
        return true;
    }
    auto res = static_cast<VkResult>(skia_rs_ganesh_vk_gpu_cmd_force_sync(VkCtx(gpu), vk_to_u64(fSubmitFence)));
    if (res != VK_SUCCESS && !gpu->isDeviceLost()) {
        SkDebugf("vkWaitForFences() failed. Error: %d\n", res);
    }
    SkASSERT(VK_SUCCESS == res || VK_ERROR_DEVICE_LOST == res);
    return res == VK_SUCCESS;
}

bool GrVkPrimaryCommandBuffer::finished(GrVkGpu* gpu) {
    SkASSERT(!fIsActive);
    if (VK_NULL_HANDLE == fSubmitFence) {
        return true;
    }
    int32_t err = 0;
    uint32_t status = skia_rs_ganesh_vk_gpu_cmd_fence_finished(VkCtx(gpu), vk_to_u64(fSubmitFence), &err);
    if (status == 0) { return true; }
    if (status == 1) { return false; }
    SkDebugf("Error getting fence status: %d\n", err);
    SK_ABORT("Got an invalid fence status");
}

void GrVkPrimaryCommandBuffer::addFinishedProc(sk_sp<skgpu::RefCntedCallback> finishedProc) {
    fFinishedProcs.push_back(std::move(finishedProc));
}

void GrVkPrimaryCommandBuffer::onReleaseResources() {
    for (auto& scb : fSecondaryCommandBuffers) { scb->releaseResources(); }
    this->callFinishedProcs();
}

void GrVkPrimaryCommandBuffer::recycleSecondaryCommandBuffers(GrVkCommandPool* cmdPool) {
    for (auto& scb : fSecondaryCommandBuffers) { scb.release()->recycle(cmdPool); }
    fSecondaryCommandBuffers.clear();
}

void GrVkPrimaryCommandBuffer::copyImage(
        const GrVkGpu* gpu, GrVkImage* srcImage, VkImageLayout srcLayout,
        GrVkImage* dstImage, VkImageLayout dstLayout, uint32_t count, const VkImageCopy* regions) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(srcImage->resource());
    this->addResource(dstImage->resource());
    skia_rs_ganesh_vk_gpu_cmd_copy_image(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(srcImage->image()), static_cast<uint32_t>(srcLayout),
            vk_to_u64(dstImage->image()), static_cast<uint32_t>(dstLayout), count, regions);
}

void GrVkPrimaryCommandBuffer::blitImage(
        const GrVkGpu* gpu, const GrManagedResource* srcRes, VkImage srcImage, VkImageLayout srcLayout,
        const GrManagedResource* dstRes, VkImage dstImage, VkImageLayout dstLayout,
        uint32_t count, const VkImageBlit* regions, VkFilter filter) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(srcRes);
    this->addResource(dstRes);
    skia_rs_ganesh_vk_gpu_cmd_blit_image(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(srcImage), static_cast<uint32_t>(srcLayout),
            vk_to_u64(dstImage), static_cast<uint32_t>(dstLayout), count, regions, static_cast<uint32_t>(filter));
}

void GrVkPrimaryCommandBuffer::blitImage(
        const GrVkGpu* gpu, const GrVkImage& srcImage, const GrVkImage& dstImage,
        uint32_t count, const VkImageBlit* regions, VkFilter filter) {
    this->blitImage(gpu, srcImage.resource(), srcImage.image(), srcImage.currentLayout(),
                    dstImage.resource(), dstImage.image(), dstImage.currentLayout(), count, regions, filter);
}

void GrVkPrimaryCommandBuffer::copyImageToBuffer(
        const GrVkGpu* gpu, GrVkImage* srcImage, VkImageLayout srcLayout,
        sk_sp<GrGpuBuffer> dstBuffer, uint32_t count, const VkBufferImageCopy* regions) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_copy_image_to_buffer(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(srcImage->image()), static_cast<uint32_t>(srcLayout),
            vk_to_u64(static_cast<GrVkBuffer*>(dstBuffer.get())->vkBuffer()), count, regions);
    this->addResource(srcImage->resource());
    this->addGrBuffer(std::move(dstBuffer));
}

void GrVkPrimaryCommandBuffer::copyBufferToImage(
        const GrVkGpu* gpu, VkBuffer srcBuffer, GrVkImage* dstImage, VkImageLayout dstLayout,
        uint32_t count, const VkBufferImageCopy* regions) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_copy_buffer_to_image(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(srcBuffer), vk_to_u64(dstImage->image()),
            static_cast<uint32_t>(dstLayout), count, regions);
    this->addResource(dstImage->resource());
}

void GrVkPrimaryCommandBuffer::fillBuffer(
        GrVkGpu* gpu, sk_sp<GrGpuBuffer> buffer, VkDeviceSize offset, VkDeviceSize size, uint32_t data) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_fill_buffer(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(static_cast<const GrVkBuffer*>(buffer.get())->vkBuffer()),
            offset, size, data);
    this->addGrBuffer(std::move(buffer));
}

void GrVkPrimaryCommandBuffer::copyBuffer(
        GrVkGpu* gpu, sk_sp<GrGpuBuffer> srcBuffer, sk_sp<GrGpuBuffer> dstBuffer,
        uint32_t regionCount, const VkBufferCopy* regions) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
#ifdef SK_DEBUG
    for (uint32_t i = 0; i < regionCount; ++i) {
        SkASSERT(skia_rs_ganesh_vk_gpu_cmd_validate_buffer_copy_region(
                regions[i].srcOffset, regions[i].dstOffset, regions[i].size,
                srcBuffer->size(), dstBuffer->size()));
    }
#endif
    skia_rs_ganesh_vk_gpu_cmd_copy_buffer(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(static_cast<GrVkBuffer*>(srcBuffer.get())->vkBuffer()),
            vk_to_u64(static_cast<GrVkBuffer*>(dstBuffer.get())->vkBuffer()), regionCount, regions);
    this->addGrBuffer(std::move(srcBuffer));
    this->addGrBuffer(std::move(dstBuffer));
}

void GrVkPrimaryCommandBuffer::updateBuffer(
        GrVkGpu* gpu, sk_sp<GrVkBuffer> dstBuffer, VkDeviceSize dstOffset, VkDeviceSize dataSize,
        const void* data) {
    SkASSERT(fIsActive && !fActiveRenderPass &&
             skia_rs_ganesh_vk_gpu_cmd_validate_update_buffer(dstOffset, dataSize));
    this->addingWork(gpu);
    skia_rs_ganesh_vk_gpu_cmd_update_buffer(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(dstBuffer->vkBuffer()), dstOffset, dataSize, data);
    this->addGrBuffer(std::move(dstBuffer));
}

void GrVkPrimaryCommandBuffer::clearColorImage(
        const GrVkGpu* gpu, GrVkImage* image, const VkClearColorValue* color,
        uint32_t count, const VkImageSubresourceRange* ranges) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(image->resource());
    skia_rs_ganesh_vk_gpu_cmd_clear_color_image(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(image->image()),
            static_cast<uint32_t>(image->currentLayout()), color, count, ranges);
}

void GrVkPrimaryCommandBuffer::clearDepthStencilImage(
        const GrVkGpu* gpu, GrVkImage* image, const VkClearDepthStencilValue* color,
        uint32_t count, const VkImageSubresourceRange* ranges) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(image->resource());
    skia_rs_ganesh_vk_gpu_cmd_clear_depth_stencil_image(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(image->image()),
            static_cast<uint32_t>(image->currentLayout()), color, count, ranges);
}

void GrVkPrimaryCommandBuffer::resolveImage(
        GrVkGpu* gpu, const GrVkImage& srcImage, const GrVkImage& dstImage,
        uint32_t count, const VkImageResolve* regions) {
    SkASSERT(fIsActive && !fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(srcImage.resource());
    this->addResource(dstImage.resource());
    skia_rs_ganesh_vk_gpu_cmd_resolve_image(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(srcImage.image()),
            static_cast<uint32_t>(srcImage.currentLayout()), vk_to_u64(dstImage.image()),
            static_cast<uint32_t>(dstImage.currentLayout()), count, regions);
}

void GrVkPrimaryCommandBuffer::onFreeGPUData(const GrVkGpu* gpu) const {
    SkASSERT(!fActiveRenderPass && fSecondaryCommandBuffers.empty());
    if (VK_NULL_HANDLE != fSubmitFence) {
        skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), SkiaRsVkDestroyKind_Fence, vk_to_u64(fSubmitFence));
    }
}

GrVkSecondaryCommandBuffer* GrVkSecondaryCommandBuffer::Create(GrVkGpu* gpu, GrVkCommandPool* cmdPool) {
    SkASSERT(cmdPool);
    void* cbRaw = nullptr;
    return skia_rs_ganesh_vk_gpu_cmd_allocate_buffer(VkCtx(gpu), vk_to_u64(cmdPool->vkCommandPool()), true, &cbRaw)
                   ? new GrVkSecondaryCommandBuffer(static_cast<VkCommandBuffer>(cbRaw), nullptr)
                   : nullptr;
}

GrVkSecondaryCommandBuffer* GrVkSecondaryCommandBuffer::Create(
        VkCommandBuffer cmdBuffer, const GrVkRenderPass* externalRenderPass) {
    return new GrVkSecondaryCommandBuffer(cmdBuffer, externalRenderPass);
}

void GrVkSecondaryCommandBuffer::begin(
        GrVkGpu* gpu, const GrVkFramebuffer* fb, const GrVkRenderPass* compatibleRP) {
    SkASSERT(!fIsActive && !this->isWrapped() && compatibleRP);
    fActiveRenderPass = compatibleRP;
    skia_rs_ganesh_vk_gpu_cmd_begin_secondary(
            VkCtx(gpu), fCmdBuffer, vk_to_u64(fActiveRenderPass->vkRenderPass()),
            fb ? vk_to_u64(fb->framebuffer()) : 0);
    fIsActive = true;
}

void GrVkSecondaryCommandBuffer::end(GrVkGpu* gpu) {
    SkASSERT(fIsActive && !this->isWrapped());
    skia_rs_ganesh_vk_gpu_cmd_end(VkCtx(gpu), fCmdBuffer);
    this->invalidateState();
    fHasWork = false;
    fIsActive = false;
}

void GrVkSecondaryCommandBuffer::recycle(GrVkCommandPool* cmdPool) {
    if (this->isWrapped()) { delete this; } else { cmdPool->recycleSecondaryCommandBuffer(this); }
}

// ============================================================================
// 2. GrVkCommandPool (`src/gpu/ganesh/vk/GrVkCommandPool.cpp`)
// ============================================================================

GrVkCommandPool* GrVkCommandPool::Create(GrVkGpu* gpu) {
    uint64_t poolRaw = 0;
    if (!skia_rs_ganesh_vk_gpu_cmd_pool_create(VkCtx(gpu), gpu->protectedContext(), gpu->queueIndex(), &poolRaw)) {
        return nullptr;
    }
    VkCommandPool pool = u64_to_vk<VkCommandPool>(poolRaw);
    GrVkPrimaryCommandBuffer* primary = GrVkPrimaryCommandBuffer::Create(gpu, pool);
    if (!primary) {
        skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), SkiaRsVkDestroyKind_CommandPool, poolRaw);
        return nullptr;
    }
    return new GrVkCommandPool(gpu, pool, primary);
}

GrVkCommandPool::GrVkCommandPool(
        GrVkGpu* gpu, VkCommandPool commandPool, GrVkPrimaryCommandBuffer* primaryCmdBuffer)
        : GrVkManagedResource(gpu), fCommandPool(commandPool), fPrimaryCommandBuffer(primaryCmdBuffer)
        , fMaxCachedSecondaryCommandBuffers(gpu->vkCaps().maxPerPoolCachedSecondaryCommandBuffers()) {}

std::unique_ptr<GrVkSecondaryCommandBuffer> GrVkCommandPool::findOrCreateSecondaryCommandBuffer(GrVkGpu* gpu) {
    if (!fAvailableSecondaryBuffers.empty()) {
        auto result = std::move(fAvailableSecondaryBuffers.back());
        fAvailableSecondaryBuffers.pop_back();
        return result;
    }
    return std::unique_ptr<GrVkSecondaryCommandBuffer>(GrVkSecondaryCommandBuffer::Create(gpu, this));
}

void GrVkCommandPool::recycleSecondaryCommandBuffer(GrVkSecondaryCommandBuffer* buffer) {
    std::unique_ptr<GrVkSecondaryCommandBuffer> scb(buffer);
    if (skia_rs_ganesh_vk_gpu_cmd_pool_should_cache_secondary(
                static_cast<size_t>(fAvailableSecondaryBuffers.size()),
                static_cast<size_t>(fMaxCachedSecondaryCommandBuffers))) {
        fAvailableSecondaryBuffers.push_back(std::move(scb));
    } else {
        skia_rs_ganesh_vk_gpu_cmd_free_buffer(VkCtx(fGpu), vk_to_u64(fCommandPool), buffer->vkCommandBuffer());
    }
}

void GrVkCommandPool::close() { fOpen = false; }

void GrVkCommandPool::reset(GrVkGpu* gpu) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(!fOpen);
    SkDEBUGCODE(VkResult res = static_cast<VkResult>)
    skia_rs_ganesh_vk_gpu_cmd_pool_reset(VkCtx(gpu), vk_to_u64(fCommandPool));
    SkASSERT(res == VK_SUCCESS || res == VK_ERROR_DEVICE_LOST);
    this->releaseResources();
    fOpen = true;
}

void GrVkCommandPool::releaseResources() {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(!fOpen);
    fPrimaryCommandBuffer->releaseResources();
    fPrimaryCommandBuffer->recycleSecondaryCommandBuffers(this);
}

void GrVkCommandPool::freeGPUData() const {
    auto* self = const_cast<GrVkCommandPool*>(this);
    self->close();
    self->releaseResources();
    fPrimaryCommandBuffer->freeGPUData(fGpu, fCommandPool);
    for (const auto& buffer : fAvailableSecondaryBuffers) {
        buffer->freeGPUData(fGpu, fCommandPool);
    }
    if (fCommandPool != VK_NULL_HANDLE) {
        skia_rs_ganesh_vk_core_destroy_handle(
                VkCtx(fGpu), SkiaRsVkDestroyKind_CommandPool, vk_to_u64(fCommandPool));
    }
}

// ============================================================================
// 3. GrVkOpsRenderPass (`src/gpu/ganesh/vk/GrVkOpsRenderPass.cpp`)
// ============================================================================

GrVkOpsRenderPass::GrVkOpsRenderPass(GrVkGpu* gpu) : fGpu(gpu) {}

void GrVkOpsRenderPass::setAttachmentLayouts(LoadFromResolve loadFromResolve) {
    AttachmentLayoutPlan plan = skia_rs_ganesh_vk_gpu_ops_plan_attachment_layouts(
            static_cast<uint32_t>(fSelfDependencyFlags), fCurrentRenderPass->hasResolveAttachment(),
            fCurrentRenderPass->hasStencilAttachment(), static_cast<uint32_t>(loadFromResolve));
    auto apply = [&](GrVkImage* img, const AttachmentTransition& t) {
        SkASSERT(img);
        img->setImageLayout(fGpu, static_cast<VkImageLayout>(t.layout), t.dst_access, t.dst_stages, false);
    };
    apply(fFramebuffer->colorAttachment(), plan.color);
    if (plan.resolve.enabled) { apply(fFramebuffer->resolveAttachment(), plan.resolve); }
    if (plan.stencil.enabled) { apply(fFramebuffer->stencilAttachment(), plan.stencil); }
}

void adjust_bounds_to_granularity(
        SkIRect* dstBounds, const SkIRect& srcBounds, const VkExtent2D& gran, int maxW, int maxH) {
    *dstBounds = from_ffi_irect(skia_rs_ganesh_vk_gpu_ops_adjust_bounds_to_granularity(
            to_ffi_irect(srcBounds), gran.width, gran.height, maxW, maxH));
}

bool GrVkOpsRenderPass::beginRenderPass(const VkClearValue& clearColor, LoadFromResolve loadFromResolve) {
    this->setAttachmentLayouts(loadFromResolve);
    auto dims = fFramebuffer->colorAttachment()->dimensions();
    const VkExtent2D& gran = fCurrentRenderPass->granularity();
    auto plan = skia_rs_ganesh_vk_gpu_ops_plan_begin_render_pass(
            static_cast<int32_t>(fOrigin), dims.width(), dims.height(), to_ffi_irect(fBounds),
            gran.width, gran.height, fCurrentRenderPass->hasResolveAttachment(),
            fGpu->vkCaps().mustLoadFullImageWithDiscardableMSAA(),
            static_cast<uint32_t>(loadFromResolve), SkToBool(fCurrentSecondaryCommandBuffer));

    SkIRect adjusted = from_ffi_irect(plan.adjusted_bounds);
    if (!fGpu->beginRenderPass(fCurrentRenderPass, fFramebuffer, &clearColor, fRenderTarget,
                               adjusted, plan.first_subpass_uses_secondary_cb)) {
        if (fCurrentSecondaryCommandBuffer) { fCurrentSecondaryCommandBuffer->end(fGpu); }
        fCurrentRenderPass = nullptr;
        return false;
    }
    if (plan.should_load_resolve_into_msaa) {
        this->loadResolveIntoMSAA(adjusted);
    }
    return true;
}

bool GrVkOpsRenderPass::init(
        const LoadAndStoreInfo& colorInfo, const LoadAndStoreInfo& resolveInfo,
        const StencilLoadAndStoreInfo& stencilInfo) {
    auto toOps = [](auto lo, auto so) {
        return GrVkRenderPass::LoadStoreOps(
                static_cast<VkAttachmentLoadOp>(skia_rs_ganesh_vk_gpu_ops_load_op_to_vk(static_cast<uint32_t>(lo))),
                static_cast<VkAttachmentStoreOp>(skia_rs_ganesh_vk_gpu_ops_store_op_to_vk(static_cast<uint32_t>(so))));
    };
    auto rpHandle = fFramebuffer->compatibleRenderPassHandle();
    SkASSERT(rpHandle.isValid());
    fCurrentRenderPass = fGpu->resourceProvider().findRenderPass(
            rpHandle, toOps(colorInfo.fLoadOp, colorInfo.fStoreOp),
            toOps(resolveInfo.fLoadOp, resolveInfo.fStoreOp),
            toOps(stencilInfo.fLoadOp, stencilInfo.fStoreOp));
    if (!fCurrentRenderPass) {
        return false;
    }
    if (!fGpu->vkCaps().preferPrimaryOverSecondaryCommandBuffers()) {
        SkASSERT(fGpu->cmdPool());
        fCurrentSecondaryCommandBuffer = fGpu->cmdPool()->findOrCreateSecondaryCommandBuffer(fGpu);
        if (!fCurrentSecondaryCommandBuffer) {
            fCurrentRenderPass = nullptr;
            return false;
        }
        fCurrentSecondaryCommandBuffer->begin(fGpu, fFramebuffer.get(), fCurrentRenderPass);
    }
    VkClearValue vkClearColor;
    memcpy(vkClearColor.color.float32, colorInfo.fClearColor.data(), 4 * sizeof(float));
    return this->beginRenderPass(vkClearColor, fLoadFromResolve);
}

bool GrVkOpsRenderPass::initWrapped() {
    SkASSERT(fFramebuffer->isExternal());
    fCurrentRenderPass = fFramebuffer->externalRenderPass();
    SkASSERT(fCurrentRenderPass);
    fCurrentRenderPass->ref();
    fCurrentSecondaryCommandBuffer = fFramebuffer->externalCommandBuffer();
    return SkToBool(fCurrentSecondaryCommandBuffer);
}

GrVkOpsRenderPass::~GrVkOpsRenderPass() { this->reset(); }
GrGpu* GrVkOpsRenderPass::gpu() { return fGpu; }

GrVkCommandBuffer* GrVkOpsRenderPass::currentCommandBuffer() {
    if (fCurrentSecondaryCommandBuffer) { return fCurrentSecondaryCommandBuffer.get(); }
    SkASSERT(fGpu->currentCommandBuffer());
    return fGpu->currentCommandBuffer();
}

void GrVkOpsRenderPass::loadResolveIntoMSAA(const SkIRect& nativeBounds) {
    fGpu->loadMSAAFromResolve(this->currentCommandBuffer(), *fCurrentRenderPass,
                              fFramebuffer->colorAttachment(), fFramebuffer->resolveAttachment(), nativeBounds);
    fGpu->currentCommandBuffer()->nexSubpass(fGpu, SkToBool(fCurrentSecondaryCommandBuffer));
    SkASSERT(fFramebuffer->resolveAttachment());
    fFramebuffer->resolveAttachment()->updateImageLayout(VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);
}

void GrVkOpsRenderPass::submit() {
    if (!fRenderTarget) { return; }
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return; }
    if (this->wrapsSecondaryCommandBuffer()) {
        fFramebuffer->returnExternalGrSecondaryCommandBuffer(std::move(fCurrentSecondaryCommandBuffer));
        return;
    }
    if (fCurrentSecondaryCommandBuffer) {
        fGpu->submitSecondaryCommandBuffer(std::move(fCurrentSecondaryCommandBuffer));
    }
    fGpu->endRenderPass(fRenderTarget, fOrigin, fBounds);
}

bool GrVkOpsRenderPass::set(
        GrRenderTarget* rt, sk_sp<GrVkFramebuffer> framebuffer, GrSurfaceOrigin origin,
        const SkIRect& bounds, const LoadAndStoreInfo& colorInfo,
        const StencilLoadAndStoreInfo& stencilInfo, const LoadAndStoreInfo& resolveInfo,
        GrVkRenderPass::SelfDependencyFlags selfDepFlags, GrVkRenderPass::LoadFromResolve loadFromResolve,
        const TArray<GrSurfaceProxy*, true>& sampledProxies) {
    SkASSERT(!fRenderTarget && fGpu == rt->getContext()->priv().getGpu());
    SkDEBUGCODE(fIsActive = true;)
    if (!fGpu->currentCommandBuffer()) { return false; }
    this->INHERITED::set(rt, origin);

    for (GrSurfaceProxy* proxy : sampledProxies) {
        if (proxy->isInstantiated()) {
            SkASSERT(proxy->asTextureProxy());
            auto* vkTex = static_cast<GrVkTexture*>(proxy->peekTexture());
            SkASSERT(vkTex && vkTex->textureImage());
            vkTex->textureImage()->setImageLayout(
                    fGpu, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_ACCESS_SHADER_READ_BIT,
                    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, false);
        }
    }
    SkASSERT(framebuffer);
    fFramebuffer = std::move(framebuffer);
    SkASSERT(bounds.isEmpty() ||
             SkIRect::MakeSize(fFramebuffer->colorAttachment()->dimensions()).contains(bounds));
    fBounds = bounds;
    fSelfDependencyFlags = selfDepFlags;
    fLoadFromResolve = loadFromResolve;
    return this->wrapsSecondaryCommandBuffer() ? this->initWrapped()
                                               : this->init(colorInfo, resolveInfo, stencilInfo);
}

void GrVkOpsRenderPass::reset() {
    if (fCurrentSecondaryCommandBuffer) {
        SkASSERT(fGpu->cmdPool());
        fCurrentSecondaryCommandBuffer.release()->recycle(fGpu->cmdPool());
    }
    if (fCurrentRenderPass) {
        fCurrentRenderPass->unref();
        fCurrentRenderPass = nullptr;
    }
    fCurrentCBIsEmpty = true;
    fRenderTarget = nullptr;
    fFramebuffer.reset();
    fSelfDependencyFlags = GrVkRenderPass::SelfDependencyFlags::kNone;
    fLoadFromResolve = LoadFromResolve::kNo;
    fOverridePipelinesForResolveLoad = false;
    SkDEBUGCODE(fIsActive = false;)
}

bool GrVkOpsRenderPass::wrapsSecondaryCommandBuffer() const { return fFramebuffer->isExternal(); }

void GrVkOpsRenderPass::onClearStencilClip(const GrScissorState& scissor, bool insideStencilMask) {
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return; }
    GrAttachment* sb = fFramebuffer->stencilAttachment();
    SkASSERT(sb);
    VkClearRect clearRect = make_clear_rect(fOrigin, sb->width(), sb->height(), scissor);
    uint32_t stencilIndex;
    SkAssertResult(fCurrentRenderPass->stencilAttachmentIndex(&stencilIndex));
    VkClearAttachment att = {};
    att.aspectMask = VK_IMAGE_ASPECT_STENCIL_BIT;
    att.clearValue.depthStencil = {
            0.0f, skia_rs_ganesh_vk_gpu_ops_compute_stencil_clear_value(
                          insideStencilMask, GrBackendFormatStencilBits(sb->backendFormat()))};
    this->currentCommandBuffer()->clearAttachments(fGpu, 1, &att, 1, &clearRect);
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::onClear(const GrScissorState& scissor, std::array<float, 4> color) {
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return; }
    auto dims = fFramebuffer->colorAttachment()->dimensions();
    VkClearRect clearRect = make_clear_rect(fOrigin, dims.width(), dims.height(), scissor);
    uint32_t colorIndex;
    SkAssertResult(fCurrentRenderPass->colorAttachmentIndex(&colorIndex));
    VkClearAttachment att = {};
    att.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
    att.colorAttachment = colorIndex;
    att.clearValue.color = {{color[0], color[1], color[2], color[3]}};
    this->currentCommandBuffer()->clearAttachments(fGpu, 1, &att, 1, &clearRect);
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::addAdditionalRenderPass(bool mustUseSecondaryCommandBuffer) {
    SkASSERT(!this->wrapsSecondaryCommandBuffer());
    bool withResolve = fFramebuffer->resolveAttachment(), withStencil = fFramebuffer->stencilAttachment();
    AdditionalRenderPassPlan plan = skia_rs_ganesh_vk_gpu_ops_plan_additional_render_pass(
            withResolve, static_cast<uint32_t>(fCurrentRenderPass->loadFromResolve()),
            fOverridePipelinesForResolveLoad, fGpu->vkCaps().preferPrimaryOverSecondaryCommandBuffers(),
            mustUseSecondaryCommandBuffer);
    fOverridePipelinesForResolveLoad = plan.override_pipelines_for_resolve_load;
    auto loadFromResolve = static_cast<LoadFromResolve>(plan.load_from_resolve);

    SkASSERT(fCurrentRenderPass);
    fCurrentRenderPass->unref();
    fCurrentRenderPass = nullptr;

    auto* fb = static_cast<GrVkRenderTarget*>(fRenderTarget)
                       ->getFramebuffer(withResolve, withStencil, fSelfDependencyFlags, loadFromResolve);
    if (!fb) { return; }
    fFramebuffer = sk_ref_sp(fb);
    const auto& rpHandle = fFramebuffer->compatibleRenderPassHandle();
    SkASSERT(rpHandle.isValid());
    fCurrentRenderPass = fGpu->resourceProvider().findRenderPass(
            rpHandle,
            GrVkRenderPass::LoadStoreOps(static_cast<VkAttachmentLoadOp>(plan.color_load_op),
                                         static_cast<VkAttachmentStoreOp>(plan.color_store_op)),
            GrVkRenderPass::LoadStoreOps(static_cast<VkAttachmentLoadOp>(plan.resolve_load_op),
                                         static_cast<VkAttachmentStoreOp>(plan.resolve_store_op)),
            GrVkRenderPass::LoadStoreOps(static_cast<VkAttachmentLoadOp>(plan.stencil_load_op),
                                         static_cast<VkAttachmentStoreOp>(plan.stencil_store_op)));
    if (!fCurrentRenderPass) { return; }
    if (plan.use_secondary_cb) {
        SkASSERT(fGpu->cmdPool());
        fCurrentSecondaryCommandBuffer = fGpu->cmdPool()->findOrCreateSecondaryCommandBuffer(fGpu);
        if (!fCurrentSecondaryCommandBuffer) { fCurrentRenderPass = nullptr; return; }
        fCurrentSecondaryCommandBuffer->begin(fGpu, fFramebuffer.get(), fCurrentRenderPass);
    }
    VkClearValue vkClearColor = {};
    this->beginRenderPass(vkClearColor, loadFromResolve);
}

bool GrVkOpsRenderPass::inlineUpload(GrOpFlushState* state, GrDeferredTextureUploadFn& upload) {
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return false; }
    if (this->wrapsSecondaryCommandBuffer()) { return false; }
    if (fCurrentSecondaryCommandBuffer) {
        fCurrentSecondaryCommandBuffer->end(fGpu);
        fGpu->submitSecondaryCommandBuffer(std::move(fCurrentSecondaryCommandBuffer));
    }
    fGpu->endRenderPass(fRenderTarget, fOrigin, fBounds);
    bool result = state->doUpload(upload, /*shouldPrepareSurfaceForSampling=*/true);
    this->addAdditionalRenderPass(false);
    return result;
}

void GrVkOpsRenderPass::onEnd() {
    if (fCurrentSecondaryCommandBuffer && !this->wrapsSecondaryCommandBuffer()) {
        fCurrentSecondaryCommandBuffer->end(fGpu);
    }
}

bool GrVkOpsRenderPass::onBindPipeline(const GrProgramInfo& programInfo, const SkRect& drawBounds) {
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return false; }

    GrVkCommandBuffer* cb = this->currentCommandBuffer();
    fCurrentPipelineState = fGpu->resourceProvider().findOrCreateCompatiblePipelineState(
            fRenderTarget, programInfo, fCurrentRenderPass->vkRenderPass(), fOverridePipelinesForResolveLoad);
    if (!fCurrentPipelineState) { return false; }
    fCurrentPipelineState->bindPipeline(fGpu, cb);
    SkASSERT(programInfo.origin() == fOrigin);

    auto dims = fFramebuffer->colorAttachment()->dimensions();
    if (!fCurrentPipelineState->setAndBindUniforms(fGpu, dims, programInfo, cb)) { return false; }

    SkASSERT(cb->*CmdBufferAccess::kIsActive);
    const auto& pl = programInfo.pipeline();
    const auto& bi = pl.getXferProcessor().getBlendInfo();
    float blendConst[4] = {
            bi.fBlendConstant.fR, bi.fBlendConstant.fG, bi.fBlendConstant.fB, bi.fBlendConstant.fA};
    SkiaRsVkIRect outBounds = {};
    skia_rs_ganesh_vk_gpu_cmd_apply_pipeline_dynamic_state(
            VkCtx(fGpu), cb->*CmdBufferAccess::kCmdBuffer,
            to_ffi_irect(fBounds), drawBounds.fLeft, drawBounds.fTop,
            drawBounds.fRight, drawBounds.fBottom, to_ffi_irect(pl.dstReadBounds()),
            dims.width(), dims.height(), static_cast<int32_t>(fOrigin),
            !pl.isScissorTestEnabled(),
            static_cast<uint8_t>(bi.fSrcBlend), static_cast<uint8_t>(bi.fDstBlend),
            pl.writeSwizzle().asKey(), blendConst,
            &(cb->*CmdBufferAccess::kCachedViewport),
            &(cb->*CmdBufferAccess::kCachedScissor),
            cb->*CmdBufferAccess::kCachedBlendConstant,
            &outBounds);
    fCurrentPipelineBounds = from_ffi_irect(outBounds);
    SkASSERT(!pl.isScissorTestEnabled()
             ? (fCurrentPipelineBounds.isEmpty() || SkIRect::MakeSize(dims).contains(fCurrentPipelineBounds))
             : true);
    return true;
}

void GrVkOpsRenderPass::onSetScissorRect(const SkIRect& scissor) {
    GrVkCommandBuffer* cb = this->currentCommandBuffer();
    SkASSERT(cb->*CmdBufferAccess::kIsActive);
    auto dims = fFramebuffer->colorAttachment()->dimensions();
    skia_rs_ganesh_vk_gpu_cmd_set_combined_scissor(
            VkCtx(fGpu), cb->*CmdBufferAccess::kCmdBuffer,
            to_ffi_irect(fCurrentPipelineBounds), to_ffi_irect(scissor),
            dims.width(), dims.height(), static_cast<int32_t>(fOrigin),
            &(cb->*CmdBufferAccess::kCachedScissor));
}

#ifdef SK_DEBUG
static void check_sampled_texture(GrTexture* tex, GrAttachment* colorAtt, GrVkGpu* gpu) {
    SkASSERT(!tex->isProtected() || (colorAtt->isProtected() && gpu->protectedContext()));
    SkASSERT(static_cast<GrVkTexture*>(tex)->textureImage()->currentLayout() == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
}
#endif

bool GrVkOpsRenderPass::onBindTextures(
        const GrGeometryProcessor& geomProc, const GrSurfaceProxy* const geomProcTextures[],
        const GrPipeline& pipeline) {
#ifdef SK_DEBUG
    SkASSERT(fCurrentPipelineState);
    auto* colorAtt = fFramebuffer->colorAttachment();
    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        check_sampled_texture(geomProcTextures[i]->peekTexture(), colorAtt, fGpu);
    }
    pipeline.visitTextureEffects([&](const GrTextureEffect& te) { check_sampled_texture(te.texture(), colorAtt, fGpu); });
    if (GrTexture* dstTex = pipeline.peekDstTexture()) { check_sampled_texture(dstTex, colorAtt, fGpu); }
#endif
    if (!fCurrentPipelineState->setAndBindTextures(
                fGpu, geomProc, pipeline, geomProcTextures, this->currentCommandBuffer())) {
        return false;
    }
    if (fSelfDependencyFlags & SelfDependencyFlags::kForInputAttachment) {
        auto ds = fFramebuffer->colorAttachment()->inputDescSetForBlending(fGpu);
        return ds && fCurrentPipelineState->setAndBindInputAttachment(fGpu, std::move(ds), this->currentCommandBuffer());
    }
    return true;
}

void GrVkOpsRenderPass::onBindBuffers(
        sk_sp<const GrBuffer> indexBuffer, sk_sp<const GrBuffer> instanceBuffer,
        sk_sp<const GrBuffer> vertexBuffer, GrPrimitiveRestart primRestart) {
    SkASSERT(GrPrimitiveRestart::kNo == primRestart);
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return; }
    SkASSERT(fCurrentPipelineState && !fGpu->caps()->usePrimitiveRestart());
    GrVkCommandBuffer* cb = this->currentCommandBuffer();
    SkASSERT(cb);

    auto assertBuf = [](const GrBuffer* b) {
        SkDEBUGCODE(const auto* gb = static_cast<const GrGpuBuffer*>(b));
        SkASSERT(!gb->isCpuBuffer() && !gb->isMapped());
    };
    VkBuffer vVk = VK_NULL_HANDLE;
    VkBuffer iVk = VK_NULL_HANDLE;
    VkBuffer idxVk = VK_NULL_HANDLE;
    if (vertexBuffer) {
        assertBuf(vertexBuffer.get());
        vVk = static_cast<const GrVkBuffer*>(vertexBuffer.get())->vkBuffer();
        SkASSERT(vVk != VK_NULL_HANDLE);
    }
    if (instanceBuffer) {
        assertBuf(instanceBuffer.get());
        iVk = static_cast<const GrVkBuffer*>(instanceBuffer.get())->vkBuffer();
        SkASSERT(iVk != VK_NULL_HANDLE);
    }
    if (indexBuffer) {
        assertBuf(indexBuffer.get());
        idxVk = static_cast<const GrVkBuffer*>(indexBuffer.get())->vkBuffer();
        SkASSERT(idxVk != VK_NULL_HANDLE);
    }

    auto& cachedInputs = cb->*CmdBufferAccess::kBoundInputBuffers;
    auto& cachedIndex = cb->*CmdBufferAccess::kBoundIndexBuffer;
    uint32_t boundMask = skia_rs_ganesh_vk_gpu_cmd_bind_buffers(
            VkCtx(fGpu), cb->*CmdBufferAccess::kCmdBuffer,
            vk_to_u64(vVk), vk_to_u64(iVk), vk_to_u64(idxVk),
            vk_to_u64(cachedInputs[0]), vk_to_u64(cachedInputs[1]), vk_to_u64(cachedIndex));
    if (boundMask & 1u) {
        cachedInputs[0] = vVk;
        cb->addGrBuffer(std::move(vertexBuffer));
    }
    if (boundMask & 2u) {
        cachedInputs[vVk != VK_NULL_HANDLE ? 1 : 0] = iVk;
        cb->addGrBuffer(std::move(instanceBuffer));
    }
    if (boundMask & 4u) {
        cachedIndex = idxVk;
        cb->addGrBuffer(std::move(indexBuffer));
    }
}

void GrVkOpsRenderPass::onDrawInstanced(int instanceCount, int baseInstance, int vertexCount, int baseVertex) {
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return; }
    SkASSERT(fCurrentPipelineState);
    this->currentCommandBuffer()->draw(fGpu, vertexCount, instanceCount, baseVertex, baseInstance);
    fGpu->stats()->incNumDraws();
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::onDrawIndexedInstanced(
        int indexCount, int baseIndex, int instanceCount, int baseInstance, int baseVertex) {
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return; }
    SkASSERT(fCurrentPipelineState);
    this->currentCommandBuffer()->drawIndexed(fGpu, indexCount, instanceCount, baseIndex, baseVertex, baseInstance);
    fGpu->stats()->incNumDraws();
    fCurrentCBIsEmpty = false;
}

static void draw_indirect_chunks(
        GrVkGpu* gpu, GrVkCommandBuffer* cb, const GrBuffer* buf, size_t offset,
        int drawCount, size_t stride, bool indexed) {
    const uint32_t maxDrawCount = gpu->vkCaps().maxDrawIndirectDrawCount();
    uint32_t remaining = drawCount;
    while (remaining >= 1) {
        auto chunk = skia_rs_ganesh_vk_gpu_ops_next_indirect_draw_chunk(remaining, maxDrawCount, offset, stride);
        if (indexed) {
            cb->drawIndexedIndirect(gpu, sk_ref_sp(buf), chunk.offset, chunk.draw_count, stride);
        } else {
            cb->drawIndirect(gpu, sk_ref_sp(buf), chunk.offset, chunk.draw_count, stride);
        }
        remaining = chunk.remaining_draws;
        offset = chunk.next_offset;
        gpu->stats()->incNumDraws();
    }
}

void GrVkOpsRenderPass::onDrawIndirect(const GrBuffer* buf, size_t offset, int drawCount) {
    SkASSERT(!buf->isCpuBuffer());
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return; }
    SkASSERT(fGpu->vkCaps().nativeDrawIndirectSupport() && fCurrentPipelineState);
    draw_indirect_chunks(fGpu, this->currentCommandBuffer(), buf, offset, drawCount, sizeof(GrDrawIndirectCommand), false);
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::onDrawIndexedIndirect(const GrBuffer* buf, size_t offset, int drawCount) {
    SkASSERT(!buf->isCpuBuffer());
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return; }
    SkASSERT(fGpu->vkCaps().nativeDrawIndirectSupport() && fCurrentPipelineState);
    draw_indirect_chunks(fGpu, this->currentCommandBuffer(), buf, offset, drawCount, sizeof(GrDrawIndexedIndirectCommand), true);
    fCurrentCBIsEmpty = false;
}

bool GrVkOpsRenderPass::onExecuteDrawable(std::unique_ptr<SkDrawable::GpuDrawHandler> drawable) {
    if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return false; }
    if (!fCurrentSecondaryCommandBuffer) {
        fGpu->endRenderPass(fRenderTarget, fOrigin, fBounds);
        this->addAdditionalRenderPass(true);
        if (!fCurrentRenderPass) { SkASSERT(fGpu->isDeviceLost()); return false; }
    }
    SkASSERT(fCurrentSecondaryCommandBuffer);

    VkRect2D bounds = {{0, 0}, {0, 0}};
    GrVkDrawableInfo vkInfo;
    vkInfo.fSecondaryCommandBuffer = fCurrentSecondaryCommandBuffer->vkCommandBuffer();
    vkInfo.fCompatibleRenderPass = fCurrentRenderPass->vkRenderPass();
    SkAssertResult(fCurrentRenderPass->colorAttachmentIndex(&vkInfo.fColorAttachmentIndex));
    vkInfo.fFormat = fFramebuffer->colorAttachment()->imageFormat();
    vkInfo.fDrawBounds = &bounds;
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    vkInfo.fFromSwapchainOrAndroidWindow =
            fFramebuffer->colorAttachment()->vkImageInfo().fPartOfSwapchainOrAndroidWindow;
#endif
    GrBackendDrawableInfo info(vkInfo);
    this->currentCommandBuffer()->invalidateState();
    fCurrentCBIsEmpty = false;
    drawable->draw(info);
    fGpu->addDrawable(std::move(drawable));
    return true;
}
