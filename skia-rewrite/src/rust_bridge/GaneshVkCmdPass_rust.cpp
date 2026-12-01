/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.15 (`skia-rs-ganesh-vk-gpu`):
//   - src/gpu/ganesh/vk/GrVkCommandBuffer.cpp
//   - src/gpu/ganesh/vk/GrVkCommandPool.cpp
//   - src/gpu/ganesh/vk/GrVkOpsRenderPass.cpp

#include "include/core/SkDrawable.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/vk/GrBackendDrawableInfo.h"
#include "include/gpu/ganesh/vk/GrVkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/GpuRefCnt.h"
#include "src/gpu/ganesh/GrAttachment.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawIndirectCommand.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrNativeRect.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrScissorState.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrTexture.h"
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

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <functional>
#include <memory>
#include <thread>
#include <type_traits>
#include <utility>

class GrGpu;

using namespace skia_private;

namespace {

struct FfiIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct FfiVkRect2D {
    int32_t offset_x;
    int32_t offset_y;
    uint32_t extent_width;
    uint32_t extent_height;
};

struct FfiVkViewport {
    float x;
    float y;
    float width;
    float height;
    float min_depth;
    float max_depth;
};

struct FfiCmdBufferCachedState {
    uint64_t bound_input_buffers[2];
    uint64_t bound_index_buffer;
    FfiVkViewport cached_viewport;
    FfiVkRect2D cached_scissor;
    float cached_blend_constant[4];
};

struct FfiQueuedImageBarrierRange {
    uint64_t image;
    uint32_t aspect_mask;
    uint32_t base_mip_level;
    uint32_t level_count;
    uint32_t base_array_layer;
    uint32_t layer_count;
};

struct FfiSubmitErrorPlan {
    bool succeeded;
    bool wait_queue_idle;
    bool sleep_after_wait;
    bool destroy_fence;
};

struct FfiQueueSubmitPNextPlan {
    bool use_protected_submit;
    bool use_frame_boundary;
    uint32_t frame_boundary_flags;
    uint32_t wait_stage_mask;
};

struct FfiAttachmentTransition {
    bool enabled;
    uint32_t layout;
    uint32_t dst_access;
    uint32_t dst_stages;
};

struct FfiAttachmentLayoutPlan {
    FfiAttachmentTransition color;
    FfiAttachmentTransition resolve;
    FfiAttachmentTransition stencil;
};

struct FfiBeginRenderPassPlan {
    bool first_subpass_uses_secondary_cb;
    FfiIRect adjusted_bounds;
    bool should_load_resolve_into_msaa;
};

struct FfiAdditionalRenderPassPlan {
    uint32_t color_load_op;
    uint32_t color_store_op;
    uint32_t resolve_load_op;
    uint32_t resolve_store_op;
    uint32_t stencil_load_op;
    uint32_t stencil_store_op;
    uint32_t load_from_resolve;
    bool override_pipelines_for_resolve_load;
    bool use_secondary_cb;
};

struct FfiVertexInstanceBindings {
    bool has_vertex;
    uint32_t vertex_binding;
    bool has_instance;
    uint32_t instance_binding;
};

struct FfiIndirectDrawChunk {
    size_t offset;
    uint32_t draw_count;
    size_t next_offset;
    uint32_t remaining_draws;
};

template <typename H>
inline uint64_t vk_handle_to_u64(H h) {
    if constexpr (std::is_pointer_v<H>) {
        return reinterpret_cast<uintptr_t>(h);
    } else {
        return static_cast<uint64_t>(h);
    }
}

inline FfiIRect to_ffi_irect(const SkIRect& r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline SkIRect from_ffi_irect(const FfiIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline VkRect2D from_ffi_vk_rect2d(const FfiVkRect2D& r) {
    VkRect2D out;
    out.offset = {r.offset_x, r.offset_y};
    out.extent = {r.extent_width, r.extent_height};
    return out;
}

inline FfiVkViewport to_ffi_vk_viewport(const VkViewport& vp) {
    return {vp.x, vp.y, vp.width, vp.height, vp.minDepth, vp.maxDepth};
}

extern "C" {
FfiCmdBufferCachedState skia_rs_ganesh_vk_gpu_cmd_cached_state_invalidated();
bool skia_rs_ganesh_vk_gpu_cmd_viewport_bits_eq(const FfiVkViewport* a, const FfiVkViewport* b);
bool skia_rs_ganesh_vk_gpu_cmd_blend_constants_bits_eq(const float* a, const float* b);
bool skia_rs_ganesh_vk_gpu_cmd_is_valid_subpass_barrier(bool is_image_barrier,
                                                        uint32_t old_layout,
                                                        uint32_t new_layout,
                                                        uint32_t src_queue_family,
                                                        uint32_t dst_queue_family,
                                                        bool by_region);
bool skia_rs_ganesh_vk_gpu_cmd_image_barrier_overlaps_batch(
        const FfiQueuedImageBarrierRange* existing,
        size_t existing_count,
        const FfiQueuedImageBarrierRange* candidate);
uint32_t skia_rs_ganesh_vk_gpu_cmd_barrier_dependency_flags(bool barriers_by_region);
uint32_t skia_rs_ganesh_vk_gpu_cmd_classify_fence_status(int32_t vk_result);
bool skia_rs_ganesh_vk_gpu_cmd_should_retry_wait_for_fences(int32_t vk_result);
FfiSubmitErrorPlan skia_rs_ganesh_vk_gpu_cmd_plan_submit_result(
        int32_t submit_result, bool sleep_after_lost_device_wait);
FfiQueueSubmitPNextPlan skia_rs_ganesh_vk_gpu_cmd_plan_queue_submit_pnext(
        bool is_protected, bool mark_frame_boundary, bool supports_frame_boundary);
uint32_t skia_rs_ganesh_vk_gpu_cmd_pool_create_flags(bool is_protected);
bool skia_rs_ganesh_vk_gpu_cmd_pool_should_cache_secondary(size_t current_cached,
                                                           size_t max_cached);
uint32_t skia_rs_ganesh_vk_gpu_cmd_subpass_contents(bool for_secondary_cb);
uint32_t skia_rs_ganesh_vk_gpu_cmd_primary_begin_flags();
uint32_t skia_rs_ganesh_vk_gpu_cmd_secondary_begin_flags();
FfiVkRect2D skia_rs_ganesh_vk_gpu_cmd_render_pass_begin_area(FfiIRect bounds);
bool skia_rs_ganesh_vk_gpu_cmd_validate_push_constants(uint32_t offset, uint32_t size);
bool skia_rs_ganesh_vk_gpu_cmd_validate_update_buffer(uint64_t dst_offset, uint64_t data_size);
bool skia_rs_ganesh_vk_gpu_cmd_validate_buffer_copy_region(uint64_t src_offset,
                                                           uint64_t dst_offset,
                                                           uint64_t size,
                                                           uint64_t src_size,
                                                           uint64_t dst_size);

uint32_t skia_rs_ganesh_vk_gpu_ops_load_op_to_vk(uint32_t load_op);
uint32_t skia_rs_ganesh_vk_gpu_ops_store_op_to_vk(uint32_t store_op);
FfiAttachmentLayoutPlan skia_rs_ganesh_vk_gpu_ops_plan_attachment_layouts(
        uint32_t self_dep_flags,
        bool with_resolve,
        bool with_stencil,
        uint32_t load_from_resolve);
FfiIRect skia_rs_ganesh_vk_gpu_ops_adjust_bounds_to_granularity(FfiIRect src_bounds,
                                                                uint32_t granularity_w,
                                                                uint32_t granularity_h,
                                                                int32_t max_width,
                                                                int32_t max_height);
FfiBeginRenderPassPlan skia_rs_ganesh_vk_gpu_ops_plan_begin_render_pass(
        int32_t origin,
        int32_t surface_w,
        int32_t surface_h,
        FfiIRect bounds,
        uint32_t granularity_w,
        uint32_t granularity_h,
        bool has_resolve_attachment,
        bool must_load_full_image_with_discardable_msaa,
        uint32_t load_from_resolve,
        bool has_secondary_cb);
FfiVkRect2D skia_rs_ganesh_vk_gpu_ops_compute_clear_rect(int32_t origin,
                                                         int32_t surface_w,
                                                         int32_t surface_h,
                                                         bool scissor_enabled,
                                                         FfiIRect scissor_rect);
uint32_t skia_rs_ganesh_vk_gpu_ops_compute_stencil_clear_value(bool inside_stencil_mask,
                                                               int32_t stencil_bit_count);
FfiAdditionalRenderPassPlan skia_rs_ganesh_vk_gpu_ops_plan_additional_render_pass(
        bool with_resolve,
        uint32_t current_load_from_resolve,
        bool prev_override,
        bool prefer_primary,
        bool must_use_secondary);
FfiIRect skia_rs_ganesh_vk_gpu_ops_compute_pipeline_bounds(FfiIRect rp_bounds,
                                                           float draw_left,
                                                           float draw_top,
                                                           float draw_right,
                                                           float draw_bottom,
                                                           FfiIRect dst_read_bounds);
FfiIRect skia_rs_ganesh_vk_gpu_ops_compute_combined_scissor(FfiIRect pipeline_bounds,
                                                            FfiIRect scissor);
FfiVertexInstanceBindings skia_rs_ganesh_vk_gpu_ops_compute_vertex_instance_bindings(
        bool has_vertex, bool has_instance);
FfiIndirectDrawChunk skia_rs_ganesh_vk_gpu_ops_next_indirect_draw_chunk(uint32_t remaining_draws,
                                                                        uint32_t max_draw_count,
                                                                        size_t offset,
                                                                        size_t stride);
}

}  // namespace

// ============================================================================
// 1. GrVkCommandBuffer (`src/gpu/ganesh/vk/GrVkCommandBuffer.cpp`)
// ============================================================================

void GrVkCommandBuffer::invalidateState() {
    FfiCmdBufferCachedState inv = skia_rs_ganesh_vk_gpu_cmd_cached_state_invalidated();
    for (auto& boundInputBuffer : fBoundInputBuffers) {
        boundInputBuffer = VK_NULL_HANDLE;
    }
    fBoundIndexBuffer = VK_NULL_HANDLE;

    fCachedViewport.x = inv.cached_viewport.x;
    fCachedViewport.y = inv.cached_viewport.y;
    fCachedViewport.width = inv.cached_viewport.width;
    fCachedViewport.height = inv.cached_viewport.height;
    fCachedViewport.minDepth = inv.cached_viewport.min_depth;
    fCachedViewport.maxDepth = inv.cached_viewport.max_depth;

    fCachedScissor = from_ffi_vk_rect2d(inv.cached_scissor);

    for (int i = 0; i < 4; ++i) {
        fCachedBlendConstant[i] = inv.cached_blend_constant[i];
    }
}

void GrVkCommandBuffer::freeGPUData(const GrGpu* gpu, VkCommandPool cmdPool) const {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(!fIsActive);
    SkASSERT(fTrackedResources.empty());
    SkASSERT(fTrackedRecycledResources.empty());
    SkASSERT(fTrackedGpuBuffers.empty());
    SkASSERT(fTrackedGpuSurfaces.empty());
    SkASSERT(cmdPool != VK_NULL_HANDLE);
    SkASSERT(!this->isWrapped());

    const GrVkGpu* vkGpu = (const GrVkGpu*)gpu;
    GR_VK_CALL(vkGpu->vkInterface(), FreeCommandBuffers(vkGpu->device(), cmdPool, 1, &fCmdBuffer));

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

void GrVkCommandBuffer::pipelineBarrier(const GrVkGpu* gpu,
                                        const GrManagedResource* resource,
                                        VkPipelineStageFlags srcStageMask,
                                        VkPipelineStageFlags dstStageMask,
                                        bool byRegion,
                                        BarrierType barrierType,
                                        void* barrier) {
    SkASSERT(!this->isWrapped());
    SkASSERT(fIsActive);
#ifdef SK_DEBUG
    bool isValidSubpassBarrier = false;
    if (barrierType == kImageMemory_BarrierType) {
        VkImageMemoryBarrier* imgBarrier = static_cast<VkImageMemoryBarrier*>(barrier);
        isValidSubpassBarrier = skia_rs_ganesh_vk_gpu_cmd_is_valid_subpass_barrier(
                true,
                static_cast<uint32_t>(imgBarrier->oldLayout),
                static_cast<uint32_t>(imgBarrier->newLayout),
                imgBarrier->srcQueueFamilyIndex,
                imgBarrier->dstQueueFamilyIndex,
                byRegion);
    }
    SkASSERT(!fActiveRenderPass || isValidSubpassBarrier);
#endif

    if (barrierType == kBufferMemory_BarrierType) {
        const VkBufferMemoryBarrier* barrierPtr = static_cast<VkBufferMemoryBarrier*>(barrier);
        fBufferBarriers.push_back(*barrierPtr);
    } else {
        SkASSERT(barrierType == kImageMemory_BarrierType);
        const VkImageMemoryBarrier* barrierPtr = static_cast<VkImageMemoryBarrier*>(barrier);

        if (!fImageBarriers.empty()) {
            STArray<8, FfiQueuedImageBarrierRange, true> existing;
            existing.reserve_exact(fImageBarriers.size());
            for (int i = 0; i < fImageBarriers.size(); ++i) {
                const VkImageMemoryBarrier& cur = fImageBarriers[i];
                if (barrierPtr->image == cur.image) {
                    SkASSERT(barrierPtr->subresourceRange.aspectMask ==
                             cur.subresourceRange.aspectMask);
                    SkASSERT(barrierPtr->subresourceRange.baseArrayLayer ==
                             cur.subresourceRange.baseArrayLayer);
                    SkASSERT(barrierPtr->subresourceRange.layerCount ==
                             cur.subresourceRange.layerCount);
                }
                existing.push_back({
                        vk_handle_to_u64(cur.image),
                        cur.subresourceRange.aspectMask,
                        cur.subresourceRange.baseMipLevel,
                        cur.subresourceRange.levelCount,
                        cur.subresourceRange.baseArrayLayer,
                        cur.subresourceRange.layerCount,
                });
            }
            FfiQueuedImageBarrierRange cand = {
                    vk_handle_to_u64(barrierPtr->image),
                    barrierPtr->subresourceRange.aspectMask,
                    barrierPtr->subresourceRange.baseMipLevel,
                    barrierPtr->subresourceRange.levelCount,
                    barrierPtr->subresourceRange.baseArrayLayer,
                    barrierPtr->subresourceRange.layerCount,
            };
            if (skia_rs_ganesh_vk_gpu_cmd_image_barrier_overlaps_batch(
                        existing.begin(), static_cast<size_t>(existing.size()), &cand)) {
                this->submitPipelineBarriers(gpu);
            }
        }
        fImageBarriers.push_back(*barrierPtr);
    }
    fBarriersByRegion |= byRegion;
    fSrcStageMask = fSrcStageMask | srcStageMask;
    fDstStageMask = fDstStageMask | dstStageMask;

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
        SkASSERT(!fActiveRenderPass || forSelfDependency);
        SkASSERT(!this->isWrapped());
        SkASSERT(fSrcStageMask && fDstStageMask);

        if (!fBufferBarriers.empty() && fBufferBarriers.begin() == nullptr) {
            fBufferBarriers.clear();
        }
        if (!fImageBarriers.empty() && fImageBarriers.begin() == nullptr) {
            fImageBarriers.clear();
        }

        VkDependencyFlags dependencyFlags =
                skia_rs_ganesh_vk_gpu_cmd_barrier_dependency_flags(fBarriersByRegion);
        GR_VK_CALL(gpu->vkInterface(),
                   CmdPipelineBarrier(fCmdBuffer,
                                      fSrcStageMask,
                                      fDstStageMask,
                                      dependencyFlags,
                                      0,
                                      nullptr,
                                      fBufferBarriers.size(),
                                      fBufferBarriers.begin(),
                                      fImageBarriers.size(),
                                      fImageBarriers.begin()));
        fBufferBarriers.clear();
        fImageBarriers.clear();
        fBarriersByRegion = false;
        fSrcStageMask = 0;
        fDstStageMask = 0;
    }
    SkASSERT(fBufferBarriers.empty());
    SkASSERT(fImageBarriers.empty());
    SkASSERT(!fBarriersByRegion);
    SkASSERT(!fSrcStageMask);
    SkASSERT(!fDstStageMask);
}

void GrVkCommandBuffer::bindInputBuffer(GrVkGpu* gpu,
                                        uint32_t binding,
                                        sk_sp<const GrBuffer> buffer) {
    VkBuffer vkBuffer = static_cast<const GrVkBuffer*>(buffer.get())->vkBuffer();
    SkASSERT(VK_NULL_HANDLE != vkBuffer);
    SkASSERT(binding < kMaxInputBuffers);
    if (vkBuffer != fBoundInputBuffers[binding]) {
        VkDeviceSize offset = 0;
        GR_VK_CALL(gpu->vkInterface(),
                   CmdBindVertexBuffers(fCmdBuffer, binding, 1, &vkBuffer, &offset));
        fBoundInputBuffers[binding] = vkBuffer;
        this->addGrBuffer(std::move(buffer));
    }
}

void GrVkCommandBuffer::bindIndexBuffer(GrVkGpu* gpu, sk_sp<const GrBuffer> buffer) {
    VkBuffer vkBuffer = static_cast<const GrVkBuffer*>(buffer.get())->vkBuffer();
    SkASSERT(VK_NULL_HANDLE != vkBuffer);
    if (vkBuffer != fBoundIndexBuffer) {
        GR_VK_CALL(gpu->vkInterface(),
                   CmdBindIndexBuffer(fCmdBuffer, vkBuffer, /*offset=*/0, VK_INDEX_TYPE_UINT16));
        fBoundIndexBuffer = vkBuffer;
        this->addGrBuffer(std::move(buffer));
    }
}

void GrVkCommandBuffer::clearAttachments(const GrVkGpu* gpu,
                                         int numAttachments,
                                         const VkClearAttachment* attachments,
                                         int numRects,
                                         const VkClearRect* clearRects) {
    SkASSERT(fIsActive);
    SkASSERT(fActiveRenderPass);
    SkASSERT(numAttachments > 0);
    SkASSERT(numRects > 0);

    this->addingWork(gpu);

#ifdef SK_DEBUG
    for (int i = 0; i < numAttachments; ++i) {
        if (attachments[i].aspectMask == VK_IMAGE_ASPECT_COLOR_BIT) {
            uint32_t testIndex;
            SkAssertResult(fActiveRenderPass->colorAttachmentIndex(&testIndex));
            SkASSERT(testIndex == attachments[i].colorAttachment);
        }
    }
#endif
    GR_VK_CALL(gpu->vkInterface(),
               CmdClearAttachments(fCmdBuffer, numAttachments, attachments, numRects, clearRects));
    if (gpu->vkCaps().mustInvalidatePrimaryCmdBufferStateAfterClearAttachments()) {
        this->invalidateState();
    }
}

void GrVkCommandBuffer::bindDescriptorSets(const GrVkGpu* gpu,
                                           VkPipelineLayout layout,
                                           uint32_t firstSet,
                                           uint32_t setCount,
                                           const VkDescriptorSet* descriptorSets,
                                           uint32_t dynamicOffsetCount,
                                           const uint32_t* dynamicOffsets) {
    SkASSERT(fIsActive);
    GR_VK_CALL(gpu->vkInterface(),
               CmdBindDescriptorSets(fCmdBuffer,
                                     VK_PIPELINE_BIND_POINT_GRAPHICS,
                                     layout,
                                     firstSet,
                                     setCount,
                                     descriptorSets,
                                     dynamicOffsetCount,
                                     dynamicOffsets));
}

void GrVkCommandBuffer::bindPipeline(const GrVkGpu* gpu, sk_sp<const GrVkPipeline> pipeline) {
    SkASSERT(fIsActive);
    GR_VK_CALL(gpu->vkInterface(),
               CmdBindPipeline(fCmdBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline->pipeline()));
    this->addResource(std::move(pipeline));
}

void GrVkCommandBuffer::pushConstants(const GrVkGpu* gpu,
                                      VkPipelineLayout layout,
                                      VkShaderStageFlags stageFlags,
                                      uint32_t offset,
                                      uint32_t size,
                                      const void* values) {
    SkASSERT(fIsActive);
    SkASSERT(skia_rs_ganesh_vk_gpu_cmd_validate_push_constants(offset, size));
    GR_VK_CALL(gpu->vkInterface(),
               CmdPushConstants(fCmdBuffer, layout, stageFlags, offset, size, values));
}

void GrVkCommandBuffer::drawIndexed(const GrVkGpu* gpu,
                                    uint32_t indexCount,
                                    uint32_t instanceCount,
                                    uint32_t firstIndex,
                                    int32_t vertexOffset,
                                    uint32_t firstInstance) {
    SkASSERT(fIsActive);
    SkASSERT(fActiveRenderPass);
    this->addingWork(gpu);
    GR_VK_CALL(gpu->vkInterface(),
               CmdDrawIndexed(
                       fCmdBuffer, indexCount, instanceCount, firstIndex, vertexOffset, firstInstance));
}

void GrVkCommandBuffer::draw(const GrVkGpu* gpu,
                             uint32_t vertexCount,
                             uint32_t instanceCount,
                             uint32_t firstVertex,
                             uint32_t firstInstance) {
    SkASSERT(fIsActive);
    SkASSERT(fActiveRenderPass);
    this->addingWork(gpu);
    GR_VK_CALL(gpu->vkInterface(),
               CmdDraw(fCmdBuffer, vertexCount, instanceCount, firstVertex, firstInstance));
}

void GrVkCommandBuffer::drawIndirect(const GrVkGpu* gpu,
                                     sk_sp<const GrBuffer> indirectBuffer,
                                     VkDeviceSize offset,
                                     uint32_t drawCount,
                                     uint32_t stride) {
    SkASSERT(fIsActive);
    SkASSERT(fActiveRenderPass);
    SkASSERT(!indirectBuffer->isCpuBuffer());
    this->addingWork(gpu);
    VkBuffer vkBuffer = static_cast<const GrVkBuffer*>(indirectBuffer.get())->vkBuffer();
    GR_VK_CALL(gpu->vkInterface(),
               CmdDrawIndirect(fCmdBuffer, vkBuffer, offset, drawCount, stride));
    this->addGrBuffer(std::move(indirectBuffer));
}

void GrVkCommandBuffer::drawIndexedIndirect(const GrVkGpu* gpu,
                                            sk_sp<const GrBuffer> indirectBuffer,
                                            VkDeviceSize offset,
                                            uint32_t drawCount,
                                            uint32_t stride) {
    SkASSERT(fIsActive);
    SkASSERT(fActiveRenderPass);
    SkASSERT(!indirectBuffer->isCpuBuffer());
    this->addingWork(gpu);
    VkBuffer vkBuffer = static_cast<const GrVkBuffer*>(indirectBuffer.get())->vkBuffer();
    GR_VK_CALL(gpu->vkInterface(),
               CmdDrawIndexedIndirect(fCmdBuffer, vkBuffer, offset, drawCount, stride));
    this->addGrBuffer(std::move(indirectBuffer));
}

void GrVkCommandBuffer::setViewport(const GrVkGpu* gpu,
                                    uint32_t firstViewport,
                                    uint32_t viewportCount,
                                    const VkViewport* viewports) {
    SkASSERT(fIsActive);
    SkASSERT(1 == viewportCount);
    FfiVkViewport a = to_ffi_vk_viewport(viewports[0]);
    FfiVkViewport b = to_ffi_vk_viewport(fCachedViewport);
    if (!skia_rs_ganesh_vk_gpu_cmd_viewport_bits_eq(&a, &b)) {
        GR_VK_CALL(gpu->vkInterface(),
                   CmdSetViewport(fCmdBuffer, firstViewport, viewportCount, viewports));
        fCachedViewport = viewports[0];
    }
}

void GrVkCommandBuffer::setScissor(const GrVkGpu* gpu,
                                   uint32_t firstScissor,
                                   uint32_t scissorCount,
                                   const VkRect2D* scissors) {
    SkASSERT(fIsActive);
    SkASSERT(1 == scissorCount);
    if (0 != memcmp(scissors, &fCachedScissor, sizeof(VkRect2D))) {
        GR_VK_CALL(gpu->vkInterface(),
                   CmdSetScissor(fCmdBuffer, firstScissor, scissorCount, scissors));
        fCachedScissor = scissors[0];
    }
}

void GrVkCommandBuffer::setBlendConstants(const GrVkGpu* gpu, const float blendConstants[4]) {
    SkASSERT(fIsActive);
    if (!skia_rs_ganesh_vk_gpu_cmd_blend_constants_bits_eq(blendConstants, fCachedBlendConstant)) {
        GR_VK_CALL(gpu->vkInterface(), CmdSetBlendConstants(fCmdBuffer, blendConstants));
        memcpy(fCachedBlendConstant, blendConstants, 4 * sizeof(float));
    }
}

void GrVkCommandBuffer::addingWork(const GrVkGpu* gpu) {
    this->submitPipelineBarriers(gpu);
    fHasWork = true;
}

// PrimaryCommandBuffer
GrVkPrimaryCommandBuffer::~GrVkPrimaryCommandBuffer() {
    SkASSERT(!fActiveRenderPass);
}

GrVkPrimaryCommandBuffer* GrVkPrimaryCommandBuffer::Create(GrVkGpu* gpu, VkCommandPool cmdPool) {
    const VkCommandBufferAllocateInfo cmdInfo = {
            VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
            nullptr,
            cmdPool,
            VK_COMMAND_BUFFER_LEVEL_PRIMARY,
            1,
    };

    VkCommandBuffer cmdBuffer;
    VkResult err;
    GR_VK_CALL_RESULT(gpu, err, AllocateCommandBuffers(gpu->device(), &cmdInfo, &cmdBuffer));
    if (err) {
        return nullptr;
    }
    return new GrVkPrimaryCommandBuffer(cmdBuffer);
}

void GrVkPrimaryCommandBuffer::begin(GrVkGpu* gpu) {
    SkASSERT(!fIsActive);
    VkCommandBufferBeginInfo cmdBufferBeginInfo;
    memset(&cmdBufferBeginInfo, 0, sizeof(VkCommandBufferBeginInfo));
    cmdBufferBeginInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
    cmdBufferBeginInfo.pNext = nullptr;
    cmdBufferBeginInfo.flags = skia_rs_ganesh_vk_gpu_cmd_primary_begin_flags();
    cmdBufferBeginInfo.pInheritanceInfo = nullptr;

    GR_VK_CALL_ERRCHECK(gpu, BeginCommandBuffer(fCmdBuffer, &cmdBufferBeginInfo));
    fIsActive = true;
}

void GrVkPrimaryCommandBuffer::end(GrVkGpu* gpu, bool abandoningBuffer) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);

    if (!abandoningBuffer) {
        this->submitPipelineBarriers(gpu);
        GR_VK_CALL_ERRCHECK(gpu, EndCommandBuffer(fCmdBuffer));
    }
    this->invalidateState();
    fIsActive = false;
    fHasWork = false;
}

bool GrVkPrimaryCommandBuffer::beginRenderPass(GrVkGpu* gpu,
                                               const GrVkRenderPass* renderPass,
                                               sk_sp<const GrVkFramebuffer> framebuffer,
                                               const VkClearValue clearValues[],
                                               const GrSurface* target,
                                               const SkIRect& bounds,
                                               bool forSecondaryCB) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    SkASSERT(framebuffer);

    this->addingWork(gpu);

    VkRenderPassBeginInfo beginInfo;
    VkRect2D renderArea = from_ffi_vk_rect2d(
            skia_rs_ganesh_vk_gpu_cmd_render_pass_begin_area(to_ffi_irect(bounds)));

    memset(&beginInfo, 0, sizeof(VkRenderPassBeginInfo));
    beginInfo.sType = VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO;
    beginInfo.pNext = nullptr;
    beginInfo.renderPass = renderPass->vkRenderPass();
    beginInfo.framebuffer = framebuffer->framebuffer();
    beginInfo.renderArea = renderArea;
    beginInfo.clearValueCount = renderPass->clearValueCount();
    beginInfo.pClearValues = clearValues;

    VkSubpassContents contents =
            static_cast<VkSubpassContents>(skia_rs_ganesh_vk_gpu_cmd_subpass_contents(forSecondaryCB));

    GR_VK_CALL(gpu->vkInterface(), CmdBeginRenderPass(fCmdBuffer, &beginInfo, contents));
    fActiveRenderPass = renderPass;
    this->addResource(renderPass);
    this->addResource(std::move(framebuffer));
    this->addGrSurface(sk_ref_sp(target));
    return true;
}

void GrVkPrimaryCommandBuffer::endRenderPass(const GrVkGpu* gpu) {
    SkASSERT(fIsActive);
    SkASSERT(fActiveRenderPass);
    this->addingWork(gpu);
    GR_VK_CALL(gpu->vkInterface(), CmdEndRenderPass(fCmdBuffer));
    fActiveRenderPass = nullptr;
}

void GrVkPrimaryCommandBuffer::nexSubpass(GrVkGpu* gpu, bool forSecondaryCB) {
    SkASSERT(fIsActive);
    SkASSERT(fActiveRenderPass);
    VkSubpassContents contents =
            static_cast<VkSubpassContents>(skia_rs_ganesh_vk_gpu_cmd_subpass_contents(forSecondaryCB));
    GR_VK_CALL(gpu->vkInterface(), CmdNextSubpass(fCmdBuffer, contents));
}

void GrVkPrimaryCommandBuffer::executeCommands(const GrVkGpu* gpu,
                                               std::unique_ptr<GrVkSecondaryCommandBuffer> buffer) {
    SkASSERT(fIsActive);
    SkASSERT(!buffer->fIsActive);
    SkASSERT(fActiveRenderPass);
    SkASSERT(fActiveRenderPass->isCompatible(*buffer->fActiveRenderPass));

    this->addingWork(gpu);

    GR_VK_CALL(gpu->vkInterface(), CmdExecuteCommands(fCmdBuffer, 1, &buffer->fCmdBuffer));
    fSecondaryCommandBuffers.push_back(std::move(buffer));
    this->invalidateState();
}

static VkResult submit_to_queue(GrVkGpu* gpu,
                                VkQueue queue,
                                VkFence fence,
                                uint32_t waitCount,
                                const VkSemaphore* waitSemaphores,
                                const VkPipelineStageFlags* waitStages,
                                uint32_t commandBufferCount,
                                const VkCommandBuffer* commandBuffers,
                                uint32_t signalCount,
                                const VkSemaphore* signalSemaphores,
                                GrProtected protectedContext,
                                const GrSubmitInfo& info) {
    FfiQueueSubmitPNextPlan plan = skia_rs_ganesh_vk_gpu_cmd_plan_queue_submit_pnext(
            protectedContext == GrProtected::kYes,
            info.fMarkBoundary == GrMarkFrameBoundary::kYes,
            gpu->vkCaps().supportsFrameBoundary());

    void* pNext = nullptr;

    VkProtectedSubmitInfo protectedSubmitInfo;
    if (plan.use_protected_submit) {
        memset(&protectedSubmitInfo, 0, sizeof(VkProtectedSubmitInfo));
        protectedSubmitInfo.sType = VK_STRUCTURE_TYPE_PROTECTED_SUBMIT_INFO;
        protectedSubmitInfo.pNext = pNext;
        protectedSubmitInfo.protectedSubmit = VK_TRUE;
        pNext = &protectedSubmitInfo;
    }

    VkFrameBoundaryEXT frameBoundary;
    if (plan.use_frame_boundary) {
        memset(&frameBoundary, 0, sizeof(VkFrameBoundaryEXT));
        frameBoundary.sType = VK_STRUCTURE_TYPE_FRAME_BOUNDARY_EXT;
        frameBoundary.pNext = pNext;
        frameBoundary.flags = plan.frame_boundary_flags;
        frameBoundary.frameID = info.fFrameID;
        pNext = &frameBoundary;
    }

    VkSubmitInfo submitInfo;
    memset(&submitInfo, 0, sizeof(VkSubmitInfo));
    submitInfo.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
    submitInfo.pNext = pNext;
    submitInfo.waitSemaphoreCount = waitCount;
    submitInfo.pWaitSemaphores = waitSemaphores;
    submitInfo.pWaitDstStageMask = waitStages;
    submitInfo.commandBufferCount = commandBufferCount;
    submitInfo.pCommandBuffers = commandBuffers;
    submitInfo.signalSemaphoreCount = signalCount;
    submitInfo.pSignalSemaphores = signalSemaphores;
    VkResult result;
    GR_VK_CALL_RESULT(gpu, result, QueueSubmit(queue, 1, &submitInfo, fence));
    return result;
}

bool GrVkPrimaryCommandBuffer::submitToQueue(
        GrVkGpu* gpu,
        VkQueue queue,
        TArray<GrVkSemaphore::Resource*>& signalSemaphores,
        TArray<GrVkSemaphore::Resource*>& waitSemaphores,
        const GrSubmitInfo& submitInfo) {
    SkASSERT(!fIsActive);

    VkResult err;
    if (VK_NULL_HANDLE == fSubmitFence) {
        VkFenceCreateInfo fenceInfo;
        memset(&fenceInfo, 0, sizeof(VkFenceCreateInfo));
        fenceInfo.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO;
        GR_VK_CALL_RESULT(gpu, err, CreateFence(gpu->device(), &fenceInfo, nullptr, &fSubmitFence));
        if (err) {
            fSubmitFence = VK_NULL_HANDLE;
            return false;
        }
    } else {
        GR_VK_CALL_RESULT(gpu, err, ResetFences(gpu->device(), 1, &fSubmitFence));
        SkASSERT(err == VK_SUCCESS);
    }

    int signalCount = signalSemaphores.size();
    int waitCount = waitSemaphores.size();

    VkResult submitResult;

    if (0 == signalCount && 0 == waitCount) {
        submitResult = submit_to_queue(gpu,
                                       queue,
                                       fSubmitFence,
                                       0,
                                       nullptr,
                                       nullptr,
                                       1,
                                       &fCmdBuffer,
                                       0,
                                       nullptr,
                                       GrProtected(gpu->protectedContext()),
                                       submitInfo);
    } else {
        FfiQueueSubmitPNextPlan pnextPlan = skia_rs_ganesh_vk_gpu_cmd_plan_queue_submit_pnext(
                gpu->protectedContext(),
                submitInfo.fMarkBoundary == GrMarkFrameBoundary::kYes,
                gpu->vkCaps().supportsFrameBoundary());

        TArray<VkSemaphore> vkSignalSems(signalCount);
        for (int i = 0; i < signalCount; ++i) {
            if (signalSemaphores[i]->shouldSignal()) {
                this->addResource(signalSemaphores[i]);
                vkSignalSems.push_back(signalSemaphores[i]->semaphore());
            }
        }

        TArray<VkSemaphore> vkWaitSems(waitCount);
        TArray<VkPipelineStageFlags> vkWaitStages(waitCount);
        for (int i = 0; i < waitCount; ++i) {
            if (waitSemaphores[i]->shouldWait()) {
                this->addResource(waitSemaphores[i]);
                vkWaitSems.push_back(waitSemaphores[i]->semaphore());
                vkWaitStages.push_back(pnextPlan.wait_stage_mask);
            }
        }
        submitResult = submit_to_queue(gpu,
                                       queue,
                                       fSubmitFence,
                                       vkWaitSems.size(),
                                       vkWaitSems.begin(),
                                       vkWaitStages.begin(),
                                       1,
                                       &fCmdBuffer,
                                       vkSignalSems.size(),
                                       vkSignalSems.begin(),
                                       GrProtected(gpu->protectedContext()),
                                       submitInfo);
        if (submitResult == VK_SUCCESS) {
            for (int i = 0; i < signalCount; ++i) {
                signalSemaphores[i]->markAsSignaled();
            }
            for (int i = 0; i < waitCount; ++i) {
                waitSemaphores[i]->markAsWaited();
            }
        }
    }

    FfiSubmitErrorPlan errPlan = skia_rs_ganesh_vk_gpu_cmd_plan_submit_result(
            static_cast<int32_t>(submitResult), gpu->vkCaps().sleepAfterLostDeviceWait());
    if (!errPlan.succeeded) {
        if (errPlan.wait_queue_idle) {
            GR_VK_CALL(gpu->vkInterface(), QueueWaitIdle(queue));
            if (errPlan.sleep_after_wait) {
                std::this_thread::sleep_for(std::chrono::milliseconds(1));
            }
        } else {
            SkASSERT(submitResult == VK_ERROR_OUT_OF_HOST_MEMORY ||
                     submitResult == VK_ERROR_OUT_OF_DEVICE_MEMORY);
        }

        if (errPlan.destroy_fence) {
            GR_VK_CALL(gpu->vkInterface(), DestroyFence(gpu->device(), fSubmitFence, nullptr));
            fSubmitFence = VK_NULL_HANDLE;
        }
        return false;
    }
    return true;
}

bool GrVkPrimaryCommandBuffer::forceSync(GrVkGpu* gpu) {
    if (fSubmitFence == VK_NULL_HANDLE) {
        return true;
    }
    VkResult result = VK_TIMEOUT;
    while (skia_rs_ganesh_vk_gpu_cmd_should_retry_wait_for_fences(static_cast<int32_t>(result))) {
        GR_VK_CALL_RESULT_NOCHECK(
                gpu, result, WaitForFences(gpu->device(), 1, &fSubmitFence, true, UINT64_MAX));
    }
    if (result != VK_SUCCESS && !gpu->isDeviceLost()) {
        SkDebugf("vkWaitForFences() failed. Error: %d\n", result);
    }
    SkASSERT(VK_SUCCESS == result || VK_ERROR_DEVICE_LOST == result);
    return result == VK_SUCCESS;
}

bool GrVkPrimaryCommandBuffer::finished(GrVkGpu* gpu) {
    SkASSERT(!fIsActive);
    if (VK_NULL_HANDLE == fSubmitFence) {
        return true;
    }

    VkResult err;
    GR_VK_CALL_RESULT_NOCHECK(gpu, err, GetFenceStatus(gpu->device(), fSubmitFence));
    uint32_t status = skia_rs_ganesh_vk_gpu_cmd_classify_fence_status(static_cast<int32_t>(err));
    switch (status) {
        case 0:  // Finished
            return true;
        case 1:  // NotReady
            return false;
        default:
            SkDebugf("Error getting fence status: %d\n", err);
            SK_ABORT("Got an invalid fence status");
    }
}

void GrVkPrimaryCommandBuffer::addFinishedProc(sk_sp<skgpu::RefCntedCallback> finishedProc) {
    fFinishedProcs.push_back(std::move(finishedProc));
}

void GrVkPrimaryCommandBuffer::onReleaseResources() {
    for (int i = 0; i < fSecondaryCommandBuffers.size(); ++i) {
        fSecondaryCommandBuffers[i]->releaseResources();
    }
    this->callFinishedProcs();
}

void GrVkPrimaryCommandBuffer::recycleSecondaryCommandBuffers(GrVkCommandPool* cmdPool) {
    for (int i = 0; i < fSecondaryCommandBuffers.size(); ++i) {
        fSecondaryCommandBuffers[i].release()->recycle(cmdPool);
    }
    fSecondaryCommandBuffers.clear();
}

void GrVkPrimaryCommandBuffer::copyImage(const GrVkGpu* gpu,
                                         GrVkImage* srcImage,
                                         VkImageLayout srcLayout,
                                         GrVkImage* dstImage,
                                         VkImageLayout dstLayout,
                                         uint32_t copyRegionCount,
                                         const VkImageCopy* copyRegions) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(srcImage->resource());
    this->addResource(dstImage->resource());
    GR_VK_CALL(gpu->vkInterface(),
               CmdCopyImage(fCmdBuffer,
                            srcImage->image(),
                            srcLayout,
                            dstImage->image(),
                            dstLayout,
                            copyRegionCount,
                            copyRegions));
}

void GrVkPrimaryCommandBuffer::blitImage(const GrVkGpu* gpu,
                                         const GrManagedResource* srcResource,
                                         VkImage srcImage,
                                         VkImageLayout srcLayout,
                                         const GrManagedResource* dstResource,
                                         VkImage dstImage,
                                         VkImageLayout dstLayout,
                                         uint32_t blitRegionCount,
                                         const VkImageBlit* blitRegions,
                                         VkFilter filter) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(srcResource);
    this->addResource(dstResource);
    GR_VK_CALL(gpu->vkInterface(),
               CmdBlitImage(fCmdBuffer,
                            srcImage,
                            srcLayout,
                            dstImage,
                            dstLayout,
                            blitRegionCount,
                            blitRegions,
                            filter));
}

void GrVkPrimaryCommandBuffer::blitImage(const GrVkGpu* gpu,
                                         const GrVkImage& srcImage,
                                         const GrVkImage& dstImage,
                                         uint32_t blitRegionCount,
                                         const VkImageBlit* blitRegions,
                                         VkFilter filter) {
    this->blitImage(gpu,
                    srcImage.resource(),
                    srcImage.image(),
                    srcImage.currentLayout(),
                    dstImage.resource(),
                    dstImage.image(),
                    dstImage.currentLayout(),
                    blitRegionCount,
                    blitRegions,
                    filter);
}

void GrVkPrimaryCommandBuffer::copyImageToBuffer(const GrVkGpu* gpu,
                                                 GrVkImage* srcImage,
                                                 VkImageLayout srcLayout,
                                                 sk_sp<GrGpuBuffer> dstBuffer,
                                                 uint32_t copyRegionCount,
                                                 const VkBufferImageCopy* copyRegions) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
    GrVkBuffer* vkBuffer = static_cast<GrVkBuffer*>(dstBuffer.get());
    GR_VK_CALL(gpu->vkInterface(),
               CmdCopyImageToBuffer(fCmdBuffer,
                                    srcImage->image(),
                                    srcLayout,
                                    vkBuffer->vkBuffer(),
                                    copyRegionCount,
                                    copyRegions));
    this->addResource(srcImage->resource());
    this->addGrBuffer(std::move(dstBuffer));
}

void GrVkPrimaryCommandBuffer::copyBufferToImage(const GrVkGpu* gpu,
                                                 VkBuffer srcBuffer,
                                                 GrVkImage* dstImage,
                                                 VkImageLayout dstLayout,
                                                 uint32_t copyRegionCount,
                                                 const VkBufferImageCopy* copyRegions) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
    GR_VK_CALL(gpu->vkInterface(),
               CmdCopyBufferToImage(fCmdBuffer,
                                    srcBuffer,
                                    dstImage->image(),
                                    dstLayout,
                                    copyRegionCount,
                                    copyRegions));
    this->addResource(dstImage->resource());
}

void GrVkPrimaryCommandBuffer::fillBuffer(GrVkGpu* gpu,
                                          sk_sp<GrGpuBuffer> buffer,
                                          VkDeviceSize offset,
                                          VkDeviceSize size,
                                          uint32_t data) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
    const GrVkBuffer* bufferVk = static_cast<GrVkBuffer*>(buffer.get());
    GR_VK_CALL(gpu->vkInterface(),
               CmdFillBuffer(fCmdBuffer, bufferVk->vkBuffer(), offset, size, data));
    this->addGrBuffer(std::move(buffer));
}

void GrVkPrimaryCommandBuffer::copyBuffer(GrVkGpu* gpu,
                                          sk_sp<GrGpuBuffer> srcBuffer,
                                          sk_sp<GrGpuBuffer> dstBuffer,
                                          uint32_t regionCount,
                                          const VkBufferCopy* regions) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
#ifdef SK_DEBUG
    for (uint32_t i = 0; i < regionCount; ++i) {
        const VkBufferCopy& region = regions[i];
        SkASSERT(skia_rs_ganesh_vk_gpu_cmd_validate_buffer_copy_region(
                region.srcOffset, region.dstOffset, region.size, srcBuffer->size(), dstBuffer->size()));
    }
#endif
    const GrVkBuffer* srcVk = static_cast<GrVkBuffer*>(srcBuffer.get());
    const GrVkBuffer* dstVk = static_cast<GrVkBuffer*>(dstBuffer.get());
    GR_VK_CALL(gpu->vkInterface(),
               CmdCopyBuffer(fCmdBuffer, srcVk->vkBuffer(), dstVk->vkBuffer(), regionCount, regions));
    this->addGrBuffer(std::move(srcBuffer));
    this->addGrBuffer(std::move(dstBuffer));
}

void GrVkPrimaryCommandBuffer::updateBuffer(GrVkGpu* gpu,
                                            sk_sp<GrVkBuffer> dstBuffer,
                                            VkDeviceSize dstOffset,
                                            VkDeviceSize dataSize,
                                            const void* data) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    SkASSERT(skia_rs_ganesh_vk_gpu_cmd_validate_update_buffer(dstOffset, dataSize));
    this->addingWork(gpu);
    GR_VK_CALL(gpu->vkInterface(),
               CmdUpdateBuffer(fCmdBuffer,
                               dstBuffer->vkBuffer(),
                               dstOffset,
                               dataSize,
                               (const uint32_t*)data));
    this->addGrBuffer(std::move(dstBuffer));
}

void GrVkPrimaryCommandBuffer::clearColorImage(const GrVkGpu* gpu,
                                               GrVkImage* image,
                                               const VkClearColorValue* color,
                                               uint32_t subRangeCount,
                                               const VkImageSubresourceRange* subRanges) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(image->resource());
    GR_VK_CALL(gpu->vkInterface(),
               CmdClearColorImage(fCmdBuffer,
                                  image->image(),
                                  image->currentLayout(),
                                  color,
                                  subRangeCount,
                                  subRanges));
}

void GrVkPrimaryCommandBuffer::clearDepthStencilImage(const GrVkGpu* gpu,
                                                      GrVkImage* image,
                                                      const VkClearDepthStencilValue* color,
                                                      uint32_t subRangeCount,
                                                      const VkImageSubresourceRange* subRanges) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(image->resource());
    GR_VK_CALL(gpu->vkInterface(),
               CmdClearDepthStencilImage(fCmdBuffer,
                                         image->image(),
                                         image->currentLayout(),
                                         color,
                                         subRangeCount,
                                         subRanges));
}

void GrVkPrimaryCommandBuffer::resolveImage(GrVkGpu* gpu,
                                            const GrVkImage& srcImage,
                                            const GrVkImage& dstImage,
                                            uint32_t regionCount,
                                            const VkImageResolve* regions) {
    SkASSERT(fIsActive);
    SkASSERT(!fActiveRenderPass);
    this->addingWork(gpu);
    this->addResource(srcImage.resource());
    this->addResource(dstImage.resource());
    GR_VK_CALL(gpu->vkInterface(),
               CmdResolveImage(fCmdBuffer,
                               srcImage.image(),
                               srcImage.currentLayout(),
                               dstImage.image(),
                               dstImage.currentLayout(),
                               regionCount,
                               regions));
}

void GrVkPrimaryCommandBuffer::onFreeGPUData(const GrVkGpu* gpu) const {
    SkASSERT(!fActiveRenderPass);
    if (VK_NULL_HANDLE != fSubmitFence) {
        GR_VK_CALL(gpu->vkInterface(), DestroyFence(gpu->device(), fSubmitFence, nullptr));
    }
    SkASSERT(fSecondaryCommandBuffers.empty());
}

// SecondaryCommandBuffer
GrVkSecondaryCommandBuffer* GrVkSecondaryCommandBuffer::Create(GrVkGpu* gpu,
                                                               GrVkCommandPool* cmdPool) {
    SkASSERT(cmdPool);
    const VkCommandBufferAllocateInfo cmdInfo = {
            VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
            nullptr,
            cmdPool->vkCommandPool(),
            VK_COMMAND_BUFFER_LEVEL_SECONDARY,
            1,
    };

    VkCommandBuffer cmdBuffer;
    VkResult err;
    GR_VK_CALL_RESULT(gpu, err, AllocateCommandBuffers(gpu->device(), &cmdInfo, &cmdBuffer));
    if (err) {
        return nullptr;
    }
    return new GrVkSecondaryCommandBuffer(cmdBuffer, /*externalRenderPass=*/nullptr);
}

GrVkSecondaryCommandBuffer* GrVkSecondaryCommandBuffer::Create(
        VkCommandBuffer cmdBuffer, const GrVkRenderPass* externalRenderPass) {
    return new GrVkSecondaryCommandBuffer(cmdBuffer, externalRenderPass);
}

void GrVkSecondaryCommandBuffer::begin(GrVkGpu* gpu,
                                       const GrVkFramebuffer* framebuffer,
                                       const GrVkRenderPass* compatibleRenderPass) {
    SkASSERT(!fIsActive);
    SkASSERT(!this->isWrapped());
    SkASSERT(compatibleRenderPass);
    fActiveRenderPass = compatibleRenderPass;

    VkCommandBufferInheritanceInfo inheritanceInfo;
    memset(&inheritanceInfo, 0, sizeof(VkCommandBufferInheritanceInfo));
    inheritanceInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_INHERITANCE_INFO;
    inheritanceInfo.pNext = nullptr;
    inheritanceInfo.renderPass = fActiveRenderPass->vkRenderPass();
    inheritanceInfo.subpass = 0;
    inheritanceInfo.framebuffer = framebuffer ? framebuffer->framebuffer() : VK_NULL_HANDLE;
    inheritanceInfo.occlusionQueryEnable = false;
    inheritanceInfo.queryFlags = 0;
    inheritanceInfo.pipelineStatistics = 0;

    VkCommandBufferBeginInfo cmdBufferBeginInfo;
    memset(&cmdBufferBeginInfo, 0, sizeof(VkCommandBufferBeginInfo));
    cmdBufferBeginInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
    cmdBufferBeginInfo.pNext = nullptr;
    cmdBufferBeginInfo.flags = skia_rs_ganesh_vk_gpu_cmd_secondary_begin_flags();
    cmdBufferBeginInfo.pInheritanceInfo = &inheritanceInfo;

    GR_VK_CALL_ERRCHECK(gpu, BeginCommandBuffer(fCmdBuffer, &cmdBufferBeginInfo));

    fIsActive = true;
}

void GrVkSecondaryCommandBuffer::end(GrVkGpu* gpu) {
    SkASSERT(fIsActive);
    SkASSERT(!this->isWrapped());
    GR_VK_CALL_ERRCHECK(gpu, EndCommandBuffer(fCmdBuffer));
    this->invalidateState();
    fHasWork = false;
    fIsActive = false;
}

void GrVkSecondaryCommandBuffer::recycle(GrVkCommandPool* cmdPool) {
    if (this->isWrapped()) {
        delete this;
    } else {
        cmdPool->recycleSecondaryCommandBuffer(this);
    }
}

// ============================================================================
// 2. GrVkCommandPool (`src/gpu/ganesh/vk/GrVkCommandPool.cpp`)
// ============================================================================

GrVkCommandPool* GrVkCommandPool::Create(GrVkGpu* gpu) {
    VkCommandPoolCreateFlags cmdPoolCreateFlags =
            skia_rs_ganesh_vk_gpu_cmd_pool_create_flags(gpu->protectedContext());

    const VkCommandPoolCreateInfo cmdPoolInfo = {
            VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
            nullptr,
            cmdPoolCreateFlags,
            gpu->queueIndex(),
    };
    VkResult result;
    VkCommandPool pool;
    GR_VK_CALL_RESULT(gpu, result, CreateCommandPool(gpu->device(), &cmdPoolInfo, nullptr, &pool));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    GrVkPrimaryCommandBuffer* primaryCmdBuffer = GrVkPrimaryCommandBuffer::Create(gpu, pool);
    if (!primaryCmdBuffer) {
        GR_VK_CALL(gpu->vkInterface(), DestroyCommandPool(gpu->device(), pool, nullptr));
        return nullptr;
    }

    return new GrVkCommandPool(gpu, pool, primaryCmdBuffer);
}

GrVkCommandPool::GrVkCommandPool(GrVkGpu* gpu,
                                 VkCommandPool commandPool,
                                 GrVkPrimaryCommandBuffer* primaryCmdBuffer)
        : GrVkManagedResource(gpu)
        , fCommandPool(commandPool)
        , fPrimaryCommandBuffer(primaryCmdBuffer)
        , fMaxCachedSecondaryCommandBuffers(
                  gpu->vkCaps().maxPerPoolCachedSecondaryCommandBuffers()) {}

std::unique_ptr<GrVkSecondaryCommandBuffer> GrVkCommandPool::findOrCreateSecondaryCommandBuffer(
        GrVkGpu* gpu) {
    std::unique_ptr<GrVkSecondaryCommandBuffer> result;
    if (!fAvailableSecondaryBuffers.empty()) {
        result = std::move(fAvailableSecondaryBuffers.back());
        fAvailableSecondaryBuffers.pop_back();
    } else {
        result.reset(GrVkSecondaryCommandBuffer::Create(gpu, this));
    }
    return result;
}

void GrVkCommandPool::recycleSecondaryCommandBuffer(GrVkSecondaryCommandBuffer* buffer) {
    std::unique_ptr<GrVkSecondaryCommandBuffer> scb(buffer);
    if (skia_rs_ganesh_vk_gpu_cmd_pool_should_cache_secondary(
                static_cast<size_t>(fAvailableSecondaryBuffers.size()),
                static_cast<size_t>(fMaxCachedSecondaryCommandBuffers))) {
        fAvailableSecondaryBuffers.push_back(std::move(scb));
    } else {
        VkCommandBuffer vkBuffer = buffer->vkCommandBuffer();
        GR_VK_CALL(fGpu->vkInterface(),
                   FreeCommandBuffers(fGpu->device(), fCommandPool, 1, &vkBuffer));
    }
}

void GrVkCommandPool::close() {
    fOpen = false;
}

void GrVkCommandPool::reset(GrVkGpu* gpu) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(!fOpen);
    SkDEBUGCODE(VkResult result =)
    GR_VK_CALL(gpu->vkInterface(), ResetCommandPool(gpu->device(), fCommandPool, 0));
    SkASSERT(result == VK_SUCCESS || result == VK_ERROR_DEVICE_LOST);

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
    GrVkCommandPool* nonConstThis = const_cast<GrVkCommandPool*>(this);
    nonConstThis->close();
    nonConstThis->releaseResources();
    fPrimaryCommandBuffer->freeGPUData(fGpu, fCommandPool);
    for (const auto& buffer : fAvailableSecondaryBuffers) {
        buffer->freeGPUData(fGpu, fCommandPool);
    }
    if (fCommandPool != VK_NULL_HANDLE) {
        GR_VK_CALL(fGpu->vkInterface(), DestroyCommandPool(fGpu->device(), fCommandPool, nullptr));
    }
}

// ============================================================================
// 3. GrVkOpsRenderPass (`src/gpu/ganesh/vk/GrVkOpsRenderPass.cpp`)
// ============================================================================

GrVkOpsRenderPass::GrVkOpsRenderPass(GrVkGpu* gpu) : fGpu(gpu) {}

void GrVkOpsRenderPass::setAttachmentLayouts(LoadFromResolve loadFromResolve) {
    bool withStencil = fCurrentRenderPass->hasStencilAttachment();
    bool withResolve = fCurrentRenderPass->hasResolveAttachment();

    FfiAttachmentLayoutPlan plan = skia_rs_ganesh_vk_gpu_ops_plan_attachment_layouts(
            static_cast<uint32_t>(fSelfDependencyFlags),
            withResolve,
            withStencil,
            static_cast<uint32_t>(loadFromResolve));

    fFramebuffer->colorAttachment()->setImageLayout(
            fGpu,
            static_cast<VkImageLayout>(plan.color.layout),
            plan.color.dst_access,
            plan.color.dst_stages,
            false);

    if (plan.resolve.enabled) {
        GrVkImage* resolveAttachment = fFramebuffer->resolveAttachment();
        SkASSERT(resolveAttachment);
        resolveAttachment->setImageLayout(fGpu,
                                          static_cast<VkImageLayout>(plan.resolve.layout),
                                          plan.resolve.dst_access,
                                          plan.resolve.dst_stages,
                                          false);
    }

    if (plan.stencil.enabled) {
        auto* vkStencil = fFramebuffer->stencilAttachment();
        SkASSERT(vkStencil);
        vkStencil->setImageLayout(fGpu,
                                  static_cast<VkImageLayout>(plan.stencil.layout),
                                  plan.stencil.dst_access,
                                  plan.stencil.dst_stages,
                                  false);
    }
}

void adjust_bounds_to_granularity(SkIRect* dstBounds,
                                  const SkIRect& srcBounds,
                                  const VkExtent2D& granularity,
                                  int maxWidth,
                                  int maxHeight) {
    *dstBounds = from_ffi_irect(skia_rs_ganesh_vk_gpu_ops_adjust_bounds_to_granularity(
            to_ffi_irect(srcBounds), granularity.width, granularity.height, maxWidth, maxHeight));
}

bool GrVkOpsRenderPass::beginRenderPass(const VkClearValue& clearColor,
                                        LoadFromResolve loadFromResolve) {
    this->setAttachmentLayouts(loadFromResolve);

    auto dimensions = fFramebuffer->colorAttachment()->dimensions();
    const VkExtent2D& granularity = fCurrentRenderPass->granularity();

    FfiBeginRenderPassPlan plan = skia_rs_ganesh_vk_gpu_ops_plan_begin_render_pass(
            static_cast<int32_t>(fOrigin),
            dimensions.width(),
            dimensions.height(),
            to_ffi_irect(fBounds),
            granularity.width,
            granularity.height,
            fCurrentRenderPass->hasResolveAttachment(),
            fGpu->vkCaps().mustLoadFullImageWithDiscardableMSAA(),
            static_cast<uint32_t>(loadFromResolve),
            SkToBool(fCurrentSecondaryCommandBuffer));

    SkIRect adjustedBounds = from_ffi_irect(plan.adjusted_bounds);

    if (!fGpu->beginRenderPass(fCurrentRenderPass,
                               fFramebuffer,
                               &clearColor,
                               fRenderTarget,
                               adjustedBounds,
                               plan.first_subpass_uses_secondary_cb)) {
        if (fCurrentSecondaryCommandBuffer) {
            fCurrentSecondaryCommandBuffer->end(fGpu);
        }
        fCurrentRenderPass = nullptr;
        return false;
    }

    if (plan.should_load_resolve_into_msaa) {
        this->loadResolveIntoMSAA(adjustedBounds);
    }

    return true;
}

bool GrVkOpsRenderPass::init(const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
                             const GrOpsRenderPass::LoadAndStoreInfo& resolveInfo,
                             const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo) {
    GrVkRenderPass::LoadStoreOps vkColorOps(
            static_cast<VkAttachmentLoadOp>(
                    skia_rs_ganesh_vk_gpu_ops_load_op_to_vk(static_cast<uint32_t>(colorInfo.fLoadOp))),
            static_cast<VkAttachmentStoreOp>(
                    skia_rs_ganesh_vk_gpu_ops_store_op_to_vk(static_cast<uint32_t>(colorInfo.fStoreOp))));
    GrVkRenderPass::LoadStoreOps vkResolveOps(
            static_cast<VkAttachmentLoadOp>(skia_rs_ganesh_vk_gpu_ops_load_op_to_vk(
                    static_cast<uint32_t>(resolveInfo.fLoadOp))),
            static_cast<VkAttachmentStoreOp>(skia_rs_ganesh_vk_gpu_ops_store_op_to_vk(
                    static_cast<uint32_t>(resolveInfo.fStoreOp))));
    GrVkRenderPass::LoadStoreOps vkStencilOps(
            static_cast<VkAttachmentLoadOp>(skia_rs_ganesh_vk_gpu_ops_load_op_to_vk(
                    static_cast<uint32_t>(stencilInfo.fLoadOp))),
            static_cast<VkAttachmentStoreOp>(skia_rs_ganesh_vk_gpu_ops_store_op_to_vk(
                    static_cast<uint32_t>(stencilInfo.fStoreOp))));

    GrVkResourceProvider::CompatibleRPHandle rpHandle = fFramebuffer->compatibleRenderPassHandle();
    SkASSERT(rpHandle.isValid());
    fCurrentRenderPass =
            fGpu->resourceProvider().findRenderPass(rpHandle, vkColorOps, vkResolveOps, vkStencilOps);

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
    vkClearColor.color.float32[0] = colorInfo.fClearColor[0];
    vkClearColor.color.float32[1] = colorInfo.fClearColor[1];
    vkClearColor.color.float32[2] = colorInfo.fClearColor[2];
    vkClearColor.color.float32[3] = colorInfo.fClearColor[3];

    return this->beginRenderPass(vkClearColor, fLoadFromResolve);
}

bool GrVkOpsRenderPass::initWrapped() {
    SkASSERT(fFramebuffer->isExternal());
    fCurrentRenderPass = fFramebuffer->externalRenderPass();
    SkASSERT(fCurrentRenderPass);
    fCurrentRenderPass->ref();

    fCurrentSecondaryCommandBuffer = fFramebuffer->externalCommandBuffer();
    if (!fCurrentSecondaryCommandBuffer) {
        return false;
    }
    return true;
}

GrVkOpsRenderPass::~GrVkOpsRenderPass() {
    this->reset();
}

GrGpu* GrVkOpsRenderPass::gpu() { return fGpu; }

GrVkCommandBuffer* GrVkOpsRenderPass::currentCommandBuffer() {
    if (fCurrentSecondaryCommandBuffer) {
        return fCurrentSecondaryCommandBuffer.get();
    }
    SkASSERT(fGpu->currentCommandBuffer());
    return fGpu->currentCommandBuffer();
}

void GrVkOpsRenderPass::loadResolveIntoMSAA(const SkIRect& nativeBounds) {
    fGpu->loadMSAAFromResolve(this->currentCommandBuffer(),
                              *fCurrentRenderPass,
                              fFramebuffer->colorAttachment(),
                              fFramebuffer->resolveAttachment(),
                              nativeBounds);
    fGpu->currentCommandBuffer()->nexSubpass(fGpu, SkToBool(fCurrentSecondaryCommandBuffer));

    SkASSERT(fFramebuffer->resolveAttachment());
    fFramebuffer->resolveAttachment()->updateImageLayout(VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);
}

void GrVkOpsRenderPass::submit() {
    if (!fRenderTarget) {
        return;
    }
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return;
    }

    if (this->wrapsSecondaryCommandBuffer()) {
        fFramebuffer->returnExternalGrSecondaryCommandBuffer(
                std::move(fCurrentSecondaryCommandBuffer));
        return;
    }

    if (fCurrentSecondaryCommandBuffer) {
        fGpu->submitSecondaryCommandBuffer(std::move(fCurrentSecondaryCommandBuffer));
    }
    fGpu->endRenderPass(fRenderTarget, fOrigin, fBounds);
}

bool GrVkOpsRenderPass::set(GrRenderTarget* rt,
                            sk_sp<GrVkFramebuffer> framebuffer,
                            GrSurfaceOrigin origin,
                            const SkIRect& bounds,
                            const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
                            const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo,
                            const GrOpsRenderPass::LoadAndStoreInfo& resolveInfo,
                            GrVkRenderPass::SelfDependencyFlags selfDepFlags,
                            GrVkRenderPass::LoadFromResolve loadFromResolve,
                            const TArray<GrSurfaceProxy*, true>& sampledProxies) {
    SkASSERT(!fRenderTarget);
    SkASSERT(fGpu == rt->getContext()->priv().getGpu());

#ifdef SK_DEBUG
    fIsActive = true;
#endif

    if (!fGpu->currentCommandBuffer()) {
        return false;
    }

    this->INHERITED::set(rt, origin);

    for (int i = 0; i < sampledProxies.size(); ++i) {
        if (sampledProxies[i]->isInstantiated()) {
            SkASSERT(sampledProxies[i]->asTextureProxy());
            GrVkTexture* vkTex = static_cast<GrVkTexture*>(sampledProxies[i]->peekTexture());
            SkASSERT(vkTex);
            GrVkImage* texture = vkTex->textureImage();
            SkASSERT(texture);
            texture->setImageLayout(fGpu,
                                    VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                    VK_ACCESS_SHADER_READ_BIT,
                                    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                                    false);
        }
    }

    SkASSERT(framebuffer);
    fFramebuffer = std::move(framebuffer);

    SkASSERT(bounds.isEmpty() ||
             SkIRect::MakeSize(fFramebuffer->colorAttachment()->dimensions()).contains(bounds));
    fBounds = bounds;

    fSelfDependencyFlags = selfDepFlags;
    fLoadFromResolve = loadFromResolve;

    if (this->wrapsSecondaryCommandBuffer()) {
        return this->initWrapped();
    }

    return this->init(colorInfo, resolveInfo, stencilInfo);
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

#ifdef SK_DEBUG
    fIsActive = false;
#endif
}

bool GrVkOpsRenderPass::wrapsSecondaryCommandBuffer() const {
    return fFramebuffer->isExternal();
}

void GrVkOpsRenderPass::onClearStencilClip(const GrScissorState& scissor, bool insideStencilMask) {
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return;
    }

    GrAttachment* sb = fFramebuffer->stencilAttachment();
    SkASSERT(sb);
    int stencilBitCount = GrBackendFormatStencilBits(sb->backendFormat());

    VkClearDepthStencilValue vkStencilColor;
    memset(&vkStencilColor, 0, sizeof(VkClearDepthStencilValue));
    vkStencilColor.stencil = skia_rs_ganesh_vk_gpu_ops_compute_stencil_clear_value(
            insideStencilMask, stencilBitCount);

    VkClearRect clearRect;
    clearRect.rect = from_ffi_vk_rect2d(skia_rs_ganesh_vk_gpu_ops_compute_clear_rect(
            static_cast<int32_t>(fOrigin),
            sb->width(),
            sb->height(),
            scissor.enabled(),
            scissor.enabled() ? to_ffi_irect(scissor.rect()) : FfiIRect{0, 0, 0, 0}));
    clearRect.baseArrayLayer = 0;
    clearRect.layerCount = 1;

    uint32_t stencilIndex;
    SkAssertResult(fCurrentRenderPass->stencilAttachmentIndex(&stencilIndex));

    VkClearAttachment attachment;
    attachment.aspectMask = VK_IMAGE_ASPECT_STENCIL_BIT;
    attachment.colorAttachment = 0;
    attachment.clearValue.depthStencil = vkStencilColor;

    this->currentCommandBuffer()->clearAttachments(fGpu, 1, &attachment, 1, &clearRect);
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::onClear(const GrScissorState& scissor, std::array<float, 4> color) {
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return;
    }

    VkClearColorValue vkColor = {{color[0], color[1], color[2], color[3]}};

    auto dimensions = fFramebuffer->colorAttachment()->dimensions();
    VkClearRect clearRect;
    clearRect.rect = from_ffi_vk_rect2d(skia_rs_ganesh_vk_gpu_ops_compute_clear_rect(
            static_cast<int32_t>(fOrigin),
            dimensions.width(),
            dimensions.height(),
            scissor.enabled(),
            scissor.enabled() ? to_ffi_irect(scissor.rect()) : FfiIRect{0, 0, 0, 0}));
    clearRect.baseArrayLayer = 0;
    clearRect.layerCount = 1;

    uint32_t colorIndex;
    SkAssertResult(fCurrentRenderPass->colorAttachmentIndex(&colorIndex));

    VkClearAttachment attachment;
    attachment.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
    attachment.colorAttachment = colorIndex;
    attachment.clearValue.color = vkColor;

    this->currentCommandBuffer()->clearAttachments(fGpu, 1, &attachment, 1, &clearRect);
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::addAdditionalRenderPass(bool mustUseSecondaryCommandBuffer) {
    SkASSERT(!this->wrapsSecondaryCommandBuffer());

    bool withResolve = fFramebuffer->resolveAttachment();
    bool withStencil = fFramebuffer->stencilAttachment();

    FfiAdditionalRenderPassPlan plan = skia_rs_ganesh_vk_gpu_ops_plan_additional_render_pass(
            withResolve,
            static_cast<uint32_t>(fCurrentRenderPass->loadFromResolve()),
            fOverridePipelinesForResolveLoad,
            fGpu->vkCaps().preferPrimaryOverSecondaryCommandBuffers(),
            mustUseSecondaryCommandBuffer);

    fOverridePipelinesForResolveLoad = plan.override_pipelines_for_resolve_load;

    GrVkRenderPass::LoadStoreOps vkColorOps(
            static_cast<VkAttachmentLoadOp>(plan.color_load_op),
            static_cast<VkAttachmentStoreOp>(plan.color_store_op));
    GrVkRenderPass::LoadStoreOps vkResolveOps(
            static_cast<VkAttachmentLoadOp>(plan.resolve_load_op),
            static_cast<VkAttachmentStoreOp>(plan.resolve_store_op));
    GrVkRenderPass::LoadStoreOps vkStencilOps(
            static_cast<VkAttachmentLoadOp>(plan.stencil_load_op),
            static_cast<VkAttachmentStoreOp>(plan.stencil_store_op));
    LoadFromResolve loadFromResolve = static_cast<LoadFromResolve>(plan.load_from_resolve);

    SkASSERT(fCurrentRenderPass);
    fCurrentRenderPass->unref();
    fCurrentRenderPass = nullptr;

    GrVkRenderTarget* vkRT = static_cast<GrVkRenderTarget*>(fRenderTarget);
    auto fb = vkRT->getFramebuffer(withResolve, withStencil, fSelfDependencyFlags, loadFromResolve);
    if (!fb) {
        return;
    }
    fFramebuffer = sk_ref_sp(fb);

    SkASSERT(fFramebuffer);
    const GrVkResourceProvider::CompatibleRPHandle& rpHandle =
            fFramebuffer->compatibleRenderPassHandle();
    SkASSERT(rpHandle.isValid());

    fCurrentRenderPass =
            fGpu->resourceProvider().findRenderPass(rpHandle, vkColorOps, vkResolveOps, vkStencilOps);
    if (!fCurrentRenderPass) {
        return;
    }

    if (plan.use_secondary_cb) {
        SkASSERT(fGpu->cmdPool());
        fCurrentSecondaryCommandBuffer = fGpu->cmdPool()->findOrCreateSecondaryCommandBuffer(fGpu);
        if (!fCurrentSecondaryCommandBuffer) {
            fCurrentRenderPass = nullptr;
            return;
        }
        fCurrentSecondaryCommandBuffer->begin(fGpu, fFramebuffer.get(), fCurrentRenderPass);
    }

    VkClearValue vkClearColor;
    memset(&vkClearColor, 0, sizeof(VkClearValue));

    this->beginRenderPass(vkClearColor, loadFromResolve);
}

bool GrVkOpsRenderPass::inlineUpload(GrOpFlushState* state, GrDeferredTextureUploadFn& upload) {
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return false;
    }

    if (this->wrapsSecondaryCommandBuffer()) {
        return false;
    }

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
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return false;
    }

    fCurrentPipelineBounds = from_ffi_irect(skia_rs_ganesh_vk_gpu_ops_compute_pipeline_bounds(
            to_ffi_irect(fBounds),
            drawBounds.fLeft,
            drawBounds.fTop,
            drawBounds.fRight,
            drawBounds.fBottom,
            to_ffi_irect(programInfo.pipeline().dstReadBounds())));

    GrVkCommandBuffer* currentCB = this->currentCommandBuffer();
    SkASSERT(fCurrentRenderPass);

    VkRenderPass compatibleRenderPass = fCurrentRenderPass->vkRenderPass();
    fCurrentPipelineState = fGpu->resourceProvider().findOrCreateCompatiblePipelineState(
            fRenderTarget, programInfo, compatibleRenderPass, fOverridePipelinesForResolveLoad);
    if (!fCurrentPipelineState) {
        return false;
    }

    fCurrentPipelineState->bindPipeline(fGpu, currentCB);

    SkASSERT(programInfo.origin() == fOrigin);

    auto colorAttachment = fFramebuffer->colorAttachment();
    if (!fCurrentPipelineState->setAndBindUniforms(
                fGpu, colorAttachment->dimensions(), programInfo, currentCB)) {
        return false;
    }

    if (!programInfo.pipeline().isScissorTestEnabled()) {
        GrVkPipeline::SetDynamicScissorRectState(
                fGpu, currentCB, colorAttachment->dimensions(), fOrigin, fCurrentPipelineBounds);
    }
    GrVkPipeline::SetDynamicViewportState(fGpu, currentCB, colorAttachment->dimensions());
    GrVkPipeline::SetDynamicBlendConstantState(fGpu,
                                               currentCB,
                                               programInfo.pipeline().writeSwizzle(),
                                               programInfo.pipeline().getXferProcessor());

    return true;
}

void GrVkOpsRenderPass::onSetScissorRect(const SkIRect& scissor) {
    SkIRect combinedScissorRect = from_ffi_irect(
            skia_rs_ganesh_vk_gpu_ops_compute_combined_scissor(to_ffi_irect(fCurrentPipelineBounds),
                                                               to_ffi_irect(scissor)));
    GrVkPipeline::SetDynamicScissorRectState(fGpu,
                                             this->currentCommandBuffer(),
                                             fFramebuffer->colorAttachment()->dimensions(),
                                             fOrigin,
                                             combinedScissorRect);
}

#ifdef SK_DEBUG
void check_sampled_texture(GrTexture* tex, GrAttachment* colorAttachment, GrVkGpu* gpu) {
    SkASSERT(!tex->isProtected() || (colorAttachment->isProtected() && gpu->protectedContext()));
    auto vkTex = static_cast<GrVkTexture*>(tex)->textureImage();
    SkASSERT(vkTex->currentLayout() == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
}
#endif

bool GrVkOpsRenderPass::onBindTextures(const GrGeometryProcessor& geomProc,
                                       const GrSurfaceProxy* const geomProcTextures[],
                                       const GrPipeline& pipeline) {
#ifdef SK_DEBUG
    SkASSERT(fCurrentPipelineState);
    auto colorAttachment = fFramebuffer->colorAttachment();
    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        check_sampled_texture(geomProcTextures[i]->peekTexture(), colorAttachment, fGpu);
    }
    pipeline.visitTextureEffects([&](const GrTextureEffect& te) {
        check_sampled_texture(te.texture(), colorAttachment, fGpu);
    });
    if (GrTexture* dstTexture = pipeline.peekDstTexture()) {
        check_sampled_texture(dstTexture, colorAttachment, fGpu);
    }
#endif
    if (!fCurrentPipelineState->setAndBindTextures(
                fGpu, geomProc, pipeline, geomProcTextures, this->currentCommandBuffer())) {
        return false;
    }
    if (fSelfDependencyFlags & SelfDependencyFlags::kForInputAttachment) {
        auto ds = fFramebuffer->colorAttachment()->inputDescSetForBlending(fGpu);
        if (!ds) {
            return false;
        }
        return fCurrentPipelineState->setAndBindInputAttachment(
                fGpu, std::move(ds), this->currentCommandBuffer());
    }
    return true;
}

void GrVkOpsRenderPass::onBindBuffers(sk_sp<const GrBuffer> indexBuffer,
                                      sk_sp<const GrBuffer> instanceBuffer,
                                      sk_sp<const GrBuffer> vertexBuffer,
                                      GrPrimitiveRestart primRestart) {
    SkASSERT(GrPrimitiveRestart::kNo == primRestart);
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return;
    }
    SkASSERT(fCurrentPipelineState);
    SkASSERT(!fGpu->caps()->usePrimitiveRestart());

    GrVkCommandBuffer* currCmdBuf = this->currentCommandBuffer();
    SkASSERT(currCmdBuf);

    FfiVertexInstanceBindings bindings =
            skia_rs_ganesh_vk_gpu_ops_compute_vertex_instance_bindings(SkToBool(vertexBuffer),
                                                                       SkToBool(instanceBuffer));
    if (bindings.has_vertex) {
        SkDEBUGCODE(auto* gpuVertexBuffer = static_cast<const GrGpuBuffer*>(vertexBuffer.get()));
        SkASSERT(!gpuVertexBuffer->isCpuBuffer());
        SkASSERT(!gpuVertexBuffer->isMapped());
        currCmdBuf->bindInputBuffer(fGpu, bindings.vertex_binding, std::move(vertexBuffer));
    }
    if (bindings.has_instance) {
        SkDEBUGCODE(auto* gpuInstanceBuffer =
                            static_cast<const GrGpuBuffer*>(instanceBuffer.get()));
        SkASSERT(!gpuInstanceBuffer->isCpuBuffer());
        SkASSERT(!gpuInstanceBuffer->isMapped());
        currCmdBuf->bindInputBuffer(fGpu, bindings.instance_binding, std::move(instanceBuffer));
    }
    if (indexBuffer) {
        SkDEBUGCODE(auto* gpuIndexBuffer = static_cast<const GrGpuBuffer*>(indexBuffer.get()));
        SkASSERT(!gpuIndexBuffer->isCpuBuffer());
        SkASSERT(!gpuIndexBuffer->isMapped());
        currCmdBuf->bindIndexBuffer(fGpu, std::move(indexBuffer));
    }
}

void GrVkOpsRenderPass::onDrawInstanced(int instanceCount,
                                        int baseInstance,
                                        int vertexCount,
                                        int baseVertex) {
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return;
    }
    SkASSERT(fCurrentPipelineState);
    this->currentCommandBuffer()->draw(fGpu, vertexCount, instanceCount, baseVertex, baseInstance);
    fGpu->stats()->incNumDraws();
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::onDrawIndexedInstanced(int indexCount,
                                               int baseIndex,
                                               int instanceCount,
                                               int baseInstance,
                                               int baseVertex) {
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return;
    }
    SkASSERT(fCurrentPipelineState);
    this->currentCommandBuffer()->drawIndexed(
            fGpu, indexCount, instanceCount, baseIndex, baseVertex, baseInstance);
    fGpu->stats()->incNumDraws();
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::onDrawIndirect(const GrBuffer* drawIndirectBuffer,
                                       size_t offset,
                                       int drawCount) {
    SkASSERT(!drawIndirectBuffer->isCpuBuffer());
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return;
    }
    const GrVkCaps& caps = fGpu->vkCaps();
    SkASSERT(caps.nativeDrawIndirectSupport());
    SkASSERT(fCurrentPipelineState);

    const uint32_t maxDrawCount = caps.maxDrawIndirectDrawCount();
    uint32_t remainingDraws = drawCount;
    const size_t stride = sizeof(GrDrawIndirectCommand);
    while (remainingDraws >= 1) {
        FfiIndirectDrawChunk chunk = skia_rs_ganesh_vk_gpu_ops_next_indirect_draw_chunk(
                remainingDraws, maxDrawCount, offset, stride);
        this->currentCommandBuffer()->drawIndirect(
                fGpu, sk_ref_sp(drawIndirectBuffer), chunk.offset, chunk.draw_count, stride);
        remainingDraws = chunk.remaining_draws;
        offset = chunk.next_offset;
        fGpu->stats()->incNumDraws();
    }
    fCurrentCBIsEmpty = false;
}

void GrVkOpsRenderPass::onDrawIndexedIndirect(const GrBuffer* drawIndirectBuffer,
                                              size_t offset,
                                              int drawCount) {
    SkASSERT(!drawIndirectBuffer->isCpuBuffer());
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return;
    }
    const GrVkCaps& caps = fGpu->vkCaps();
    SkASSERT(caps.nativeDrawIndirectSupport());
    SkASSERT(fCurrentPipelineState);
    const uint32_t maxDrawCount = caps.maxDrawIndirectDrawCount();
    uint32_t remainingDraws = drawCount;
    const size_t stride = sizeof(GrDrawIndexedIndirectCommand);
    while (remainingDraws >= 1) {
        FfiIndirectDrawChunk chunk = skia_rs_ganesh_vk_gpu_ops_next_indirect_draw_chunk(
                remainingDraws, maxDrawCount, offset, stride);
        this->currentCommandBuffer()->drawIndexedIndirect(
                fGpu, sk_ref_sp(drawIndirectBuffer), chunk.offset, chunk.draw_count, stride);
        remainingDraws = chunk.remaining_draws;
        offset = chunk.next_offset;
        fGpu->stats()->incNumDraws();
    }
    fCurrentCBIsEmpty = false;
}

bool GrVkOpsRenderPass::onExecuteDrawable(std::unique_ptr<SkDrawable::GpuDrawHandler> drawable) {
    if (!fCurrentRenderPass) {
        SkASSERT(fGpu->isDeviceLost());
        return false;
    }

    VkRect2D bounds;
    bounds.offset = {0, 0};
    bounds.extent = {0, 0};

    if (!fCurrentSecondaryCommandBuffer) {
        fGpu->endRenderPass(fRenderTarget, fOrigin, fBounds);
        this->addAdditionalRenderPass(true);
        if (!fCurrentRenderPass) {
            SkASSERT(fGpu->isDeviceLost());
            return false;
        }
    }
    SkASSERT(fCurrentSecondaryCommandBuffer);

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
