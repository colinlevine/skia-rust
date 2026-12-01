/*
 * Copyright 2024 Skia-RS Port
 *
 * Thin C++ bridge for Phase 4A Module P4.12 (`skia-rs-ganesh-tasks`), covering:
 * - GrOpsRenderPass.cpp
 * - GrOpFlushState.cpp
 * - GrOnFlushResourceProvider.cpp
 * - GrMeshDrawTarget.cpp
 * - GrDrawingManager.cpp
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkSurface.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/GrDeferredDisplayList.h"
#include "include/private/chromium/GrSurfaceCharacterization.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkTInternalLList.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/ganesh/GrAuditTrail.h"
#include "src/gpu/ganesh/GrBufferTransferRenderTask.h"
#include "src/gpu/ganesh/GrBufferUpdateRenderTask.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClientMappedBufferManager.h"
#include "src/gpu/ganesh/GrCopyRenderTask.h"
#include "src/gpu/ganesh/GrCpuBuffer.h"
#include "src/gpu/ganesh/GrDDLTask.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDeferredDisplayListPriv.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawIndirectCommand.h"
#include "src/gpu/ganesh/GrDrawingManager.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrGpu.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOnFlushResourceProvider.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrOpsRenderPass.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrPixmap.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrRenderTask.h"
#include "src/gpu/ganesh/GrRenderTaskCluster.h"
#include "src/gpu/ganesh/GrResourceAllocator.h"
#include "src/gpu/ganesh/GrResourceCache.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrScissorState.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrTextureResolveManager.h"
#include "src/gpu/ganesh/GrTextureResolveRenderTask.h"
#include "src/gpu/ganesh/GrThreadSafeCache.h"
#include "src/gpu/ganesh/GrTracing.h"
#include "src/gpu/ganesh/GrTransferFromRenderTask.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/GrWaitRenderTask.h"
#include "src/gpu/ganesh/GrWritePixelsRenderTask.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/gpu/ganesh/ops/OpsTask.h"
#include "src/gpu/ganesh/ops/SoftwarePathRenderer.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

using FfiDepCountCb = size_t (*)(void* ctx, size_t node_idx);
using FfiDepGetCb = size_t (*)(void* ctx, size_t node_idx, size_t dep_pos);
using FfiIndexPatternChunkCb = bool (*)(
        void* ctx, int32_t index_count, int32_t base_index,
        uint16_t min_index_value, uint16_t max_index_value, int32_t base_vertex);
using FfiDagPartitionCb = void (*)(
        void* ctx, size_t start, size_t end,
        bool has_trailing_blocker, size_t trailing_blocker);

struct FfiBoundDynamicStates {
    int32_t scissor;
    int32_t texture_binding;
    bool has_index_buffer;
    int32_t instance_buffer;
    int32_t vertex_buffer;
    int32_t pipeline_status;
};

struct FfiPrepareToDrawDecision {
    bool ok;
    bool inc_failed_draws;
    bool issue_xfer_barrier;
};

struct FfiDeferredUploadWritePlan {
    bool can_write;
    bool needs_conversion_buffer;
    size_t tight_row_bytes;
    size_t temp_buffer_bytes;
};

struct FfiResolveAndMipmapPlan {
    bool resolve_msaa;
    bool regenerate_mipmaps;
};

struct FfiDdlReplayTargetDirtyPlan {
    bool mark_msaa_dirty;
    int32_t native_msaa_dirty_rect[4];
    bool mark_mipmaps_dirty;
};

struct FfiDagTaskValidateInfo {
    bool is_active_ops_task;
    bool is_closed;
    bool is_active_resolve_task;
    bool is_atlas;
};

}  // namespace

extern "C" {

bool skia_rs_ganesh_tasks_topo_sort_partition(
        size_t node_count, uint32_t offset,
        FfiDepCountCb dep_count_cb, FfiDepGetCb dep_get_cb, void* ctx,
        uint32_t* out_assigned_indices, size_t* out_order);

bool skia_rs_ganesh_tasks_check_bind_pipeline_attributes(
        int32_t num_vertex_attributes, int32_t max_vertex_attributes);

void skia_rs_ganesh_tasks_compute_bound_dynamic_states(
        bool scissor_test_enabled, bool has_textures,
        bool has_instance_attributes, bool has_vertex_attributes,
        FfiBoundDynamicStates* out_states);

void skia_rs_ganesh_tasks_plan_prepare_to_draw(
        int32_t pipeline_status, int32_t xfer_barrier_type,
        FfiPrepareToDrawDecision* out_decision);

bool skia_rs_ganesh_tasks_should_polyfill_draw_indirect(bool native_draw_indirect_support);

bool skia_rs_ganesh_tasks_should_polyfill_draw_indexed_indirect(
        bool native_draw_indirect_support, bool native_draw_indexed_indirect_is_broken);

bool skia_rs_ganesh_tasks_plan_index_pattern_draws(
        int32_t pattern_index_count, int32_t pattern_repeat_count,
        int32_t max_pattern_repetitions_in_index_buffer,
        int32_t pattern_vertex_count, int32_t base_vertex,
        FfiIndexPatternChunkCb cb, void* ctx);

void skia_rs_ganesh_tasks_plan_deferred_upload_write(
        bool has_dst_proxy, bool has_dst_surface, bool surface_supports_write_pixels,
        int32_t src_color_type, int32_t supported_write_color_type, size_t supported_write_bpp,
        int32_t rect_width, int32_t rect_height, size_t src_row_bytes,
        bool write_pixels_row_bytes_support, FfiDeferredUploadWritePlan* out_plan);

int32_t skia_rs_ganesh_tasks_classify_mesh_draw(
        bool has_index_buffer, int32_t pattern_repeat_count);

bool skia_rs_ganesh_tasks_should_skip_draw_after_uploads(
        bool draw_upload_failure, bool deferred_upload_failed);

size_t skia_rs_ganesh_tasks_put_back_indices_bytes(int32_t index_count);
size_t skia_rs_ganesh_tasks_put_back_vertices_bytes(int32_t vertices, size_t vertex_stride);
size_t skia_rs_ganesh_tasks_vertex_writer_byte_size(int32_t count, size_t element_size);
int32_t skia_rs_ganesh_tasks_plan_instantiate_proxy(bool has_direct_context, bool is_lazy);

void skia_rs_ganesh_tasks_compute_dag_partitions(
        size_t dag_len, const int32_t* blocker_indices, size_t blocker_count,
        FfiDagPartitionCb cb, void* ctx);

bool skia_rs_ganesh_tasks_can_short_circuit_flush(
        bool proxies_empty, size_t num_semaphores,
        bool has_finished_proc, bool has_finished_with_stats_proc,
        bool access_is_no_access, bool has_new_state);

int32_t skia_rs_ganesh_tasks_cpu_buffer_cache_max_buffers(bool prefer_client_side_dynamic_buffers);

bool skia_rs_ganesh_tasks_should_abandon_on_flush_failure(
        bool all_tasks_successful, bool only_promise_instantiation_failed);

bool skia_rs_ganesh_tasks_should_submit_mid_flush(
        int32_t num_render_tasks_executed, int32_t current_submit_render_pass_count);

bool skia_rs_ganesh_tasks_adjust_blockers_on_insert_before_last(
        size_t dag_len_before, int32_t* blocker_indices, size_t blocker_count);

void skia_rs_ganesh_tasks_plan_resolve_and_mipmap(
        bool is_instantiated, bool requires_manual_msaa_resolve, bool is_msaa_dirty,
        bool is_texture_proxy, bool mipmaps_are_dirty, FfiResolveAndMipmapPlan* out_plan);

bool skia_rs_ganesh_tasks_should_create_texture_resolve_task(
        bool requires_manual_msaa_resolve, bool is_msaa_dirty,
        bool has_last_task, bool last_task_is_closed);

int32_t skia_rs_ganesh_tasks_plan_wait_task_placement(
        bool has_active_ops_task, bool active_ops_task_target_matches_proxy);

void skia_rs_ganesh_tasks_plan_ddl_replay_target_dirty(
        bool ddl_target_msaa_dirty, bool ddl_origin_bottom_left,
        int32_t ddl_backing_store_height, const int32_t* ddl_msaa_dirty_rect4,
        bool new_dest_is_mipmapped_texture, FfiDdlReplayTargetDirtyPlan* out_plan);

bool skia_rs_ganesh_tasks_validate_dag_state(
        bool has_active_ops_task, const FfiDagTaskValidateInfo* tasks, size_t count);

}  // extern "C"

// ============================================================================
// 1. GrOpsRenderPass
// ============================================================================

void GrOpsRenderPass::begin() {
    fDrawPipelineStatus = DrawPipelineStatus::kNotConfigured;
#ifdef SK_DEBUG
    fScissorStatus = DynamicStateStatus::kDisabled;
    fTextureBindingStatus = DynamicStateStatus::kDisabled;
    fHasIndexBuffer = false;
    fInstanceBufferStatus = DynamicStateStatus::kDisabled;
    fVertexBufferStatus = DynamicStateStatus::kDisabled;
#endif
    this->onBegin();
}

void GrOpsRenderPass::end() {
    this->onEnd();
    this->resetActiveBuffers();
}

void GrOpsRenderPass::clear(const GrScissorState& scissor, std::array<float, 4> color) {
    SkASSERT(fRenderTarget);
    SkASSERT(!this->gpu()->caps()->performColorClearsAsDraws());
    SkASSERT(!scissor.enabled() || !this->gpu()->caps()->performPartialClearsAsDraws());
    fDrawPipelineStatus = DrawPipelineStatus::kNotConfigured;
    this->onClear(scissor, color);
}

void GrOpsRenderPass::clearStencilClip(const GrScissorState& scissor, bool insideStencilMask) {
    SkASSERT(!this->gpu()->caps()->performStencilClearsAsDraws());
    SkASSERT(!scissor.enabled() || !this->gpu()->caps()->performPartialClearsAsDraws());
    fDrawPipelineStatus = DrawPipelineStatus::kNotConfigured;
    this->onClearStencilClip(scissor, insideStencilMask);
}

bool GrOpsRenderPass::executeDrawable(std::unique_ptr<SkDrawable::GpuDrawHandler> drawable) {
    fDrawPipelineStatus = DrawPipelineStatus::kNotConfigured;
    return this->onExecuteDrawable(std::move(drawable));
}

void GrOpsRenderPass::bindPipeline(const GrProgramInfo& programInfo, const SkRect& drawBounds) {
#ifdef SK_DEBUG
    SkASSERT(programInfo.origin() == fOrigin);
    if (programInfo.geomProc().hasInstanceAttributes()) {
        SkASSERT(this->gpu()->caps()->drawInstancedSupport());
    }
    if (programInfo.pipeline().usesConservativeRaster()) {
        SkASSERT(this->gpu()->caps()->conservativeRasterSupport());
    }
    if (programInfo.pipeline().isWireframe()) {
        SkASSERT(this->gpu()->caps()->wireframeSupport());
    }
    if (this->gpu()->caps()->twoSidedStencilRefsAndMasksMustMatch() &&
        programInfo.isStencilEnabled()) {
        const GrUserStencilSettings* stencil = programInfo.userStencilSettings();
        if (stencil->isTwoSided(programInfo.pipeline().hasStencilClip())) {
            SkASSERT(stencil->fCCWFace.fRef == stencil->fCWFace.fRef);
            SkASSERT(stencil->fCCWFace.fTestMask == stencil->fCWFace.fTestMask);
            SkASSERT(stencil->fCCWFace.fWriteMask == stencil->fCWFace.fWriteMask);
        }
    }
    programInfo.checkAllInstantiated();
    programInfo.checkMSAAAndMIPSAreResolved();
#endif

    this->resetActiveBuffers();

    if (!skia_rs_ganesh_tasks_check_bind_pipeline_attributes(
                programInfo.geomProc().numVertexAttributes(),
                this->gpu()->caps()->maxVertexAttributes())) {
        fDrawPipelineStatus = DrawPipelineStatus::kFailedToBind;
        return;
    }

    if (!this->onBindPipeline(programInfo, drawBounds)) {
        fDrawPipelineStatus = DrawPipelineStatus::kFailedToBind;
        return;
    }

    bool hasTextures = false;
#ifdef SK_DEBUG
    hasTextures = (programInfo.geomProc().numTextureSamplers() > 0);
    if (!hasTextures) {
        programInfo.pipeline().visitProxies(
                [&hasTextures](GrSurfaceProxy*, skgpu::Mipmapped) { hasTextures = true; });
    }
#endif
    FfiBoundDynamicStates ds{};
    skia_rs_ganesh_tasks_compute_bound_dynamic_states(
            programInfo.pipeline().isScissorTestEnabled(),
            hasTextures,
            programInfo.geomProc().hasInstanceAttributes(),
            programInfo.geomProc().hasVertexAttributes(),
            &ds);
#ifdef SK_DEBUG
    fScissorStatus = static_cast<DynamicStateStatus>(ds.scissor);
    fTextureBindingStatus = static_cast<DynamicStateStatus>(ds.texture_binding);
    fHasIndexBuffer = ds.has_index_buffer;
    fInstanceBufferStatus = static_cast<DynamicStateStatus>(ds.instance_buffer);
    fVertexBufferStatus = static_cast<DynamicStateStatus>(ds.vertex_buffer);
#endif
    fDrawPipelineStatus = static_cast<DrawPipelineStatus>(ds.pipeline_status);
    fXferBarrierType = programInfo.pipeline().xferBarrierType(*this->gpu()->caps());
}

void GrOpsRenderPass::setScissorRect(const SkIRect& scissor) {
    if (DrawPipelineStatus::kOk != fDrawPipelineStatus) {
        SkASSERT(DrawPipelineStatus::kNotConfigured != fDrawPipelineStatus);
        return;
    }
    SkASSERT(DynamicStateStatus::kDisabled != fScissorStatus);
    this->onSetScissorRect(scissor);
    SkDEBUGCODE(fScissorStatus = DynamicStateStatus::kConfigured);
}

void GrOpsRenderPass::bindTextures(const GrGeometryProcessor& geomProc,
                                   const GrSurfaceProxy* const geomProcTextures[],
                                   const GrPipeline& pipeline) {
#ifdef SK_DEBUG
    SkASSERT((geomProc.numTextureSamplers() > 0) == SkToBool(geomProcTextures));
    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        const auto& sampler = geomProc.textureSampler(i);
        const GrSurfaceProxy* proxy = geomProcTextures[i];
        SkASSERT(proxy);
        SkASSERT(proxy->backendFormat() == sampler.backendFormat());
        SkASSERT(proxy->backendFormat().textureType() == sampler.backendFormat().textureType());

        const GrTexture* tex = proxy->peekTexture();
        SkASSERT(tex);
        if (sampler.samplerState().mipmapped() == skgpu::Mipmapped::kYes &&
            (tex->width() != 1 || tex->height() != 1)) {
            SkASSERT(tex->mipmapped() != skgpu::Mipmapped::kYes || !tex->mipmapsAreDirty());
        }
    }
#endif

    if (DrawPipelineStatus::kOk != fDrawPipelineStatus) {
        SkASSERT(DrawPipelineStatus::kNotConfigured != fDrawPipelineStatus);
        return;
    }

    if (!this->onBindTextures(geomProc, geomProcTextures, pipeline)) {
        fDrawPipelineStatus = DrawPipelineStatus::kFailedToBind;
        return;
    }

    SkDEBUGCODE(fTextureBindingStatus = DynamicStateStatus::kConfigured);
}

void GrOpsRenderPass::bindBuffers(sk_sp<const GrBuffer> indexBuffer,
                                  sk_sp<const GrBuffer> instanceBuffer,
                                  sk_sp<const GrBuffer> vertexBuffer,
                                  GrPrimitiveRestart primRestart) {
    if (DrawPipelineStatus::kOk != fDrawPipelineStatus) {
        SkASSERT(DrawPipelineStatus::kNotConfigured != fDrawPipelineStatus);
        return;
    }

#ifdef SK_DEBUG
    if (indexBuffer) {
        fHasIndexBuffer = true;
    }

    SkASSERT((DynamicStateStatus::kDisabled == fInstanceBufferStatus) != SkToBool(instanceBuffer));
    if (instanceBuffer) {
        fInstanceBufferStatus = DynamicStateStatus::kConfigured;
    }

    SkASSERT((DynamicStateStatus::kDisabled == fVertexBufferStatus) != SkToBool(vertexBuffer));
    if (vertexBuffer) {
        fVertexBufferStatus = DynamicStateStatus::kConfigured;
    }

    if (GrPrimitiveRestart::kYes == primRestart) {
        SkASSERT(this->gpu()->caps()->usePrimitiveRestart());
    }
#endif

    this->onBindBuffers(std::move(indexBuffer), std::move(instanceBuffer), std::move(vertexBuffer),
                        primRestart);
}

bool GrOpsRenderPass::prepareToDraw() {
    FfiPrepareToDrawDecision decision{};
    skia_rs_ganesh_tasks_plan_prepare_to_draw(
            static_cast<int32_t>(fDrawPipelineStatus),
            static_cast<int32_t>(fXferBarrierType),
            &decision);
    if (!decision.ok) {
        SkASSERT(DrawPipelineStatus::kNotConfigured != fDrawPipelineStatus);
        if (decision.inc_failed_draws) {
            this->gpu()->stats()->incNumFailedDraws();
        }
        return false;
    }
    SkASSERT(DynamicStateStatus::kUninitialized != fScissorStatus);
    SkASSERT(DynamicStateStatus::kUninitialized != fTextureBindingStatus);

    if (decision.issue_xfer_barrier) {
        this->gpu()->xferBarrier(fRenderTarget, fXferBarrierType);
    }
    return true;
}

bool GrOpsRenderPass::draw(int vertexCount, int baseVertex) {
    if (!this->prepareToDraw()) {
        return false;
    }
    SkASSERT(!fHasIndexBuffer);
    SkASSERT(DynamicStateStatus::kConfigured != fInstanceBufferStatus);
    SkASSERT(DynamicStateStatus::kUninitialized != fVertexBufferStatus);
    this->onDraw(vertexCount, baseVertex);
    return true;
}

bool GrOpsRenderPass::drawIndexed(int indexCount, int baseIndex, uint16_t minIndexValue,
                                  uint16_t maxIndexValue, int baseVertex) {
    if (!this->prepareToDraw()) {
        return false;
    }
    SkASSERT(fHasIndexBuffer);
    SkASSERT(DynamicStateStatus::kConfigured != fInstanceBufferStatus);
    SkASSERT(DynamicStateStatus::kUninitialized != fVertexBufferStatus);
    this->onDrawIndexed(indexCount, baseIndex, minIndexValue, maxIndexValue, baseVertex);
    return true;
}

bool GrOpsRenderPass::drawInstanced(int instanceCount, int baseInstance, int vertexCount,
                                    int baseVertex) {
    SkASSERT(this->gpu()->caps()->drawInstancedSupport());
    if (!this->prepareToDraw()) {
        return false;
    }
    SkASSERT(!fHasIndexBuffer);
    SkASSERT(DynamicStateStatus::kUninitialized != fInstanceBufferStatus);
    SkASSERT(DynamicStateStatus::kUninitialized != fVertexBufferStatus);
    this->onDrawInstanced(instanceCount, baseInstance, vertexCount, baseVertex);
    return true;
}

bool GrOpsRenderPass::drawIndexedInstanced(int indexCount, int baseIndex, int instanceCount,
                                           int baseInstance, int baseVertex) {
    SkASSERT(this->gpu()->caps()->drawInstancedSupport());
    if (!this->prepareToDraw()) {
        return false;
    }
    SkASSERT(fHasIndexBuffer);
    SkASSERT(DynamicStateStatus::kUninitialized != fInstanceBufferStatus);
    SkASSERT(DynamicStateStatus::kUninitialized != fVertexBufferStatus);
    this->onDrawIndexedInstanced(indexCount, baseIndex, instanceCount, baseInstance, baseVertex);
    return true;
}

bool GrOpsRenderPass::drawIndirect(const GrBuffer* drawIndirectBuffer, size_t bufferOffset,
                                   int drawCount) {
    SkASSERT(this->gpu()->caps()->drawInstancedSupport());
    SkASSERT(drawIndirectBuffer->isCpuBuffer() ||
             !static_cast<const GrGpuBuffer*>(drawIndirectBuffer)->isMapped());
    if (!this->prepareToDraw()) {
        return false;
    }
    SkASSERT(!fHasIndexBuffer);
    SkASSERT(DynamicStateStatus::kUninitialized != fInstanceBufferStatus);
    SkASSERT(DynamicStateStatus::kUninitialized != fVertexBufferStatus);
    if (skia_rs_ganesh_tasks_should_polyfill_draw_indirect(
                this->gpu()->caps()->nativeDrawIndirectSupport())) {
        SkASSERT(drawIndirectBuffer->isCpuBuffer());
        auto* cpuIndirectBuffer = static_cast<const GrCpuBuffer*>(drawIndirectBuffer);
        auto* cmds = reinterpret_cast<const GrDrawIndirectCommand*>(
                cpuIndirectBuffer->data() + bufferOffset);
        for (int i = 0; i < drawCount; ++i) {
            auto [vertexCount, instanceCount, baseVertex, baseInstance] = cmds[i];
            this->onDrawInstanced(instanceCount, baseInstance, vertexCount, baseVertex);
        }
        return true;
    }
    this->onDrawIndirect(drawIndirectBuffer, bufferOffset, drawCount);
    return true;
}

bool GrOpsRenderPass::drawIndexedIndirect(const GrBuffer* drawIndirectBuffer, size_t bufferOffset,
                                          int drawCount) {
    SkASSERT(this->gpu()->caps()->drawInstancedSupport());
    SkASSERT(drawIndirectBuffer->isCpuBuffer() ||
             !static_cast<const GrGpuBuffer*>(drawIndirectBuffer)->isMapped());
    if (!this->prepareToDraw()) {
        return false;
    }
    SkASSERT(fHasIndexBuffer);
    SkASSERT(DynamicStateStatus::kUninitialized != fInstanceBufferStatus);
    SkASSERT(DynamicStateStatus::kUninitialized != fVertexBufferStatus);
    if (skia_rs_ganesh_tasks_should_polyfill_draw_indexed_indirect(
                this->gpu()->caps()->nativeDrawIndirectSupport(),
                this->gpu()->caps()->nativeDrawIndexedIndirectIsBroken())) {
        SkASSERT(drawIndirectBuffer->isCpuBuffer());
        auto* cpuIndirectBuffer = static_cast<const GrCpuBuffer*>(drawIndirectBuffer);
        auto* cmds = reinterpret_cast<const GrDrawIndexedIndirectCommand*>(
                cpuIndirectBuffer->data() + bufferOffset);
        for (int i = 0; i < drawCount; ++i) {
            auto [indexCount, instanceCount, baseIndex, baseVertex, baseInstance] = cmds[i];
            this->onDrawIndexedInstanced(indexCount, baseIndex, instanceCount, baseInstance,
                                         baseVertex);
        }
        return true;
    }
    this->onDrawIndexedIndirect(drawIndirectBuffer, bufferOffset, drawCount);
    return true;
}

bool GrOpsRenderPass::drawIndexPattern(int patternIndexCount, int patternRepeatCount,
                                       int maxPatternRepetitionsInIndexBuffer,
                                       int patternVertexCount, int baseVertex) {
    auto chunkCb = [](void* rawSelf,
                      int32_t indexCount,
                      int32_t baseIndex,
                      uint16_t minIndexValue,
                      uint16_t maxIndexValue,
                      int32_t chunkBaseVertex) -> bool {
        return static_cast<GrOpsRenderPass*>(rawSelf)->drawIndexed(
                indexCount, baseIndex, minIndexValue, maxIndexValue, chunkBaseVertex);
    };
    return skia_rs_ganesh_tasks_plan_index_pattern_draws(
            patternIndexCount,
            patternRepeatCount,
            maxPatternRepetitionsInIndexBuffer,
            patternVertexCount,
            baseVertex,
            chunkCb,
            this);
}

// ============================================================================
// 2. GrOpFlushState
// ============================================================================

GrOpFlushState::GrOpFlushState(GrGpu* gpu, GrResourceProvider* resourceProvider,
                               skgpu::TokenTracker* tokenTracker,
                               sk_sp<GrBufferAllocPool::CpuBufferCache> cpuBufferCache)
        : fVertexPool(gpu, cpuBufferCache)
        , fIndexPool(gpu, cpuBufferCache)
        , fDrawIndirectPool(gpu, std::move(cpuBufferCache))
        , fGpu(gpu)
        , fResourceProvider(resourceProvider)
        , fTokenTracker(tokenTracker) {}

const GrCaps& GrOpFlushState::caps() const {
    return *fGpu->caps();
}

GrThreadSafeCache* GrOpFlushState::threadSafeCache() const {
    return fGpu->getContext()->priv().threadSafeCache();
}

bool GrOpFlushState::executeDrawsAndUploadsForMeshDrawOp(
        const GrOp* op,
        const SkRect& chainBounds,
        const GrPipeline* pipeline,
        const GrUserStencilSettings* userStencilSettings) {
    SkASSERT(this->opsRenderPass());

    bool result = true;
    while (fCurrDraw != fDraws.end() && fCurrDraw->fOp == op && result) {
        skgpu::Token drawToken = fTokenTracker->nextFlushToken();

        bool drawUploadFailure = false;
        while (fCurrUpload != fInlineUploads.end() &&
               fCurrUpload->fUploadBeforeToken == drawToken) {
            if (!this->opsRenderPass()->inlineUpload(this, fCurrUpload->fUpload)) {
                drawUploadFailure = true;
                fDeferredUploadFailed = true;
            }
            ++fCurrUpload;
        }

        if (skia_rs_ganesh_tasks_should_skip_draw_after_uploads(
                    drawUploadFailure, fDeferredUploadFailed)) {
            fGpu->stats()->incNumFailedDraws();
            result = false;
        } else {
            GrProgramInfo programInfo(this->caps(),
                                      this->writeView(),
                                      this->usesMSAASurface(),
                                      pipeline,
                                      userStencilSettings,
                                      fCurrDraw->fGeometryProcessor,
                                      fCurrDraw->fPrimitiveType,
                                      this->renderPassBarriers(),
                                      this->colorLoadOp());

            this->bindPipelineAndScissorClip(programInfo, chainBounds);
            this->bindTextures(programInfo.geomProc(), fCurrDraw->fGeomProcProxies,
                               programInfo.pipeline());
            for (int i = 0; i < fCurrDraw->fMeshCnt; ++i) {
                if (!this->drawMesh(fCurrDraw->fMeshes[i])) {
                    result = false;
                    break;
                }
            }
        }

        fTokenTracker->issueFlushToken();
        ++fCurrDraw;
    }

    return result;
}

bool GrOpFlushState::preExecuteDraws() {
    if (!fVertexPool.unmap() ||
        !fIndexPool.unmap() ||
        !fDrawIndirectPool.unmap()) {
        this->abort();
        return false;
    }
    for (auto& upload : fASAPUploads) {
        if (!this->doUpload(upload)) {
            fDeferredUploadFailed = true;
            return false;
        }
    }
    fCurrDraw = fDraws.begin();
    fCurrUpload = fInlineUploads.begin();
    fGpu->willExecute();
    return true;
}

void GrOpFlushState::abort() {
    fCurrDraw = fDraws.end();
    fCurrUpload = fInlineUploads.end();
    if (fTokenTracker) {
        fTokenTracker->catchUpFlushToken();
    }
}

void GrOpFlushState::abandon() {
    this->abort();
    this->reset();
    fTokenTracker = nullptr;
}

void GrOpFlushState::reset() {
    SkASSERT(fCurrDraw == fDraws.end());
    SkASSERT(fCurrUpload == fInlineUploads.end());
    fVertexPool.reset();
    fIndexPool.reset();
    fDrawIndirectPool.reset();
    fASAPUploads.reset();
    fInlineUploads.reset();
    fDraws.reset();
    fArena.reset();
    fBaseDrawToken = skgpu::Token::InvalidToken();
    fDeferredUploadFailed = false;
    if (fTokenTracker) {
        fTokenTracker->issueDrawToken();
        fTokenTracker->catchUpFlushToken();
    }
}

bool GrOpFlushState::doUpload(GrDeferredTextureUploadFn& upload,
                              bool shouldPrepareSurfaceForSampling) {
    GrDeferredTextureUploadWritePixelsFn wp = [this, shouldPrepareSurfaceForSampling](
                                                      GrTextureProxy* dstProxy,
                                                      SkIRect rect,
                                                      GrColorType colorType,
                                                      const void* buffer,
                                                      size_t rowBytes) {
        GrSurface* dstSurface = dstProxy ? dstProxy->peekSurface() : nullptr;
        bool supportsWrite = dstSurface && fGpu->caps()->surfaceSupportsWritePixels(dstSurface);
        GrCaps::SupportedWrite supportedWrite{};
        size_t supportedBpp = 0;
        if (supportsWrite) {
            supportedWrite = fGpu->caps()->supportedWritePixelsColorType(
                    colorType, dstSurface->backendFormat(), colorType);
            supportedBpp = GrColorTypeBytesPerPixel(supportedWrite.fColorType);
        }

        FfiDeferredUploadWritePlan plan{};
        skia_rs_ganesh_tasks_plan_deferred_upload_write(
                dstProxy != nullptr,
                dstSurface != nullptr,
                supportsWrite,
                static_cast<int32_t>(colorType),
                static_cast<int32_t>(supportedWrite.fColorType),
                supportedBpp,
                rect.width(),
                rect.height(),
                rowBytes,
                fGpu->caps()->writePixelsRowBytesSupport(),
                &plan);

        if (!plan.can_write) {
            return false;
        }
        SkASSERT(rowBytes >= plan.tight_row_bytes);

        std::unique_ptr<char[]> tmpPixels;
        if (plan.needs_conversion_buffer) {
            tmpPixels.reset(new char[plan.temp_buffer_bytes]);
            static constexpr auto kAT = kUnknown_SkAlphaType;
            GrImageInfo srcInfo(colorType,                 kAT, nullptr, rect.size());
            GrImageInfo tmpInfo(supportedWrite.fColorType, kAT, nullptr, rect.size());
            if (!GrConvertPixels(GrPixmap(tmpInfo, tmpPixels.get(), plan.tight_row_bytes),
                                 GrCPixmap(srcInfo, buffer, rowBytes))) {
                return false;
            }
            rowBytes = plan.tight_row_bytes;
            buffer = tmpPixels.get();
        }
        return this->fGpu->writePixels(dstSurface,
                                       rect,
                                       colorType,
                                       supportedWrite.fColorType,
                                       buffer,
                                       rowBytes,
                                       shouldPrepareSurfaceForSampling);
    };
    return upload(wp);
}

skgpu::Token GrOpFlushState::addInlineUpload(GrDeferredTextureUploadFn&& upload) {
    return fInlineUploads.append(&fArena, std::move(upload), fTokenTracker->nextDrawToken())
            .fUploadBeforeToken;
}

skgpu::Token GrOpFlushState::addASAPUpload(GrDeferredTextureUploadFn&& upload) {
    fASAPUploads.append(&fArena, std::move(upload));
    return fTokenTracker->nextFlushToken();
}

void GrOpFlushState::recordDraw(
        const GrGeometryProcessor* geomProc,
        const GrSimpleMesh meshes[],
        int meshCnt,
        const GrSurfaceProxy* const geomProcProxies[],
        GrPrimitiveType primitiveType) {
    SkASSERT(fOpArgs);
    SkDEBUGCODE(fOpArgs->validate());
    bool firstDraw = fDraws.begin() == fDraws.end();
    auto& draw = fDraws.append(&fArena);
    skgpu::Token token = fTokenTracker->issueDrawToken();
    for (int i = 0; i < geomProc->numTextureSamplers(); ++i) {
        SkASSERT(geomProcProxies && geomProcProxies[i]);
        geomProcProxies[i]->ref();
    }
    draw.fGeometryProcessor = geomProc;
    draw.fGeomProcProxies = geomProcProxies;
    draw.fMeshes = meshes;
    draw.fMeshCnt = meshCnt;
    draw.fOp = fOpArgs->op();
    draw.fPrimitiveType = primitiveType;
    if (firstDraw) {
        fBaseDrawToken = token;
    }
}

void* GrOpFlushState::makeVertexSpace(size_t vertexSize, int vertexCount,
                                      sk_sp<const GrBuffer>* buffer, int* startVertex) {
    return fVertexPool.makeSpace(vertexSize, vertexCount, buffer, startVertex);
}

uint16_t* GrOpFlushState::makeIndexSpace(int indexCount, sk_sp<const GrBuffer>* buffer,
                                         int* startIndex) {
    return reinterpret_cast<uint16_t*>(fIndexPool.makeSpace(indexCount, buffer, startIndex));
}

void* GrOpFlushState::makeVertexSpaceAtLeast(size_t vertexSize, int minVertexCount,
                                             int fallbackVertexCount, sk_sp<const GrBuffer>* buffer,
                                             int* startVertex, int* actualVertexCount) {
    return fVertexPool.makeSpaceAtLeast(vertexSize, minVertexCount, fallbackVertexCount, buffer,
                                        startVertex, actualVertexCount);
}

uint16_t* GrOpFlushState::makeIndexSpaceAtLeast(int minIndexCount, int fallbackIndexCount,
                                                sk_sp<const GrBuffer>* buffer, int* startIndex,
                                                int* actualIndexCount) {
    return reinterpret_cast<uint16_t*>(fIndexPool.makeSpaceAtLeast(
            minIndexCount, fallbackIndexCount, buffer, startIndex, actualIndexCount));
}

void GrOpFlushState::putBackIndices(int indexCount) {
    fIndexPool.putBack(skia_rs_ganesh_tasks_put_back_indices_bytes(indexCount));
}

void GrOpFlushState::putBackVertices(int vertices, size_t vertexStride) {
    fVertexPool.putBack(skia_rs_ganesh_tasks_put_back_vertices_bytes(vertices, vertexStride));
}

GrAppliedClip GrOpFlushState::detachAppliedClip() {
    return fOpArgs->appliedClip() ? std::move(*fOpArgs->appliedClip()) : GrAppliedClip::Disabled();
}

sktext::gpu::StrikeCache* GrOpFlushState::strikeCache() const {
    return fGpu->getContext()->priv().getStrikeCache();
}

GrAtlasManager* GrOpFlushState::atlasManager() const {
    return fGpu->getContext()->priv().getAtlasManager();
}

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
skgpu::ganesh::SmallPathAtlasMgr* GrOpFlushState::smallPathAtlasManager() const {
    return fGpu->getContext()->priv().getSmallPathAtlasMgr();
}
#endif

bool GrOpFlushState::drawMesh(const GrSimpleMesh& mesh) {
    SkASSERT(mesh.fIsInitialized);
    int32_t kind = skia_rs_ganesh_tasks_classify_mesh_draw(
            mesh.fIndexBuffer != nullptr, mesh.fPatternRepeatCount);
    if (kind == 0) {
        this->bindBuffers(nullptr, nullptr, mesh.fVertexBuffer);
        return this->draw(mesh.fVertexCount, mesh.fBaseVertex);
    }
    this->bindBuffers(mesh.fIndexBuffer, nullptr, mesh.fVertexBuffer, mesh.fPrimitiveRestart);
    if (kind == 1) {
        return this->drawIndexed(mesh.fIndexCount,
                                 mesh.fBaseIndex,
                                 mesh.fMinIndexValue,
                                 mesh.fMaxIndexValue,
                                 mesh.fBaseVertex);
    }
    return this->drawIndexPattern(mesh.fIndexCount,
                                  mesh.fPatternRepeatCount,
                                  mesh.fMaxPatternRepetitionsInIndexBuffer,
                                  mesh.fVertexCount,
                                  mesh.fBaseVertex);
}

GrOpFlushState::Draw::~Draw() {
    for (int i = 0; i < fGeometryProcessor->numTextureSamplers(); ++i) {
        SkASSERT(fGeomProcProxies && fGeomProcProxies[i]);
        fGeomProcProxies[i]->unref();
    }
}

// ============================================================================
// 3. GrOnFlushResourceProvider
// ============================================================================

bool GrOnFlushResourceProvider::instantiateProxy(GrSurfaceProxy* proxy) {
    SkASSERT(proxy->canSkipResourceAllocator());

    auto direct = fDrawingMgr->getContext()->asDirectContext();
    int32_t action = skia_rs_ganesh_tasks_plan_instantiate_proxy(
            direct != nullptr, proxy->isLazy());
    if (action == 0) {
        return false;
    }

    auto resourceProvider = direct->priv().resourceProvider();
    if (action == 1) {
        return proxy->priv().doLazyInstantiation(resourceProvider);
    }
    return proxy->instantiate(resourceProvider);
}

const GrCaps* GrOnFlushResourceProvider::caps() const {
    return fDrawingMgr->getContext()->priv().caps();
}

#if defined(GPU_TEST_UTILS)
bool GrOnFlushResourceProvider::failFlushTimeCallbacks() const {
    return fDrawingMgr->getContext()->priv().options().fFailFlushTimeCallbacks;
}
#endif

// ============================================================================
// 4. GrMeshDrawTarget
// ============================================================================

uint32_t GrMeshDrawTarget::contextUniqueID() const {
    return this->resourceProvider()->contextUniqueID();
}

skgpu::VertexWriter GrMeshDrawTarget::makeVertexWriter(
        size_t vertexSize, int vertexCount, sk_sp<const GrBuffer>* buffer, int* startVertex) {
    void* p = this->makeVertexSpace(vertexSize, vertexCount, buffer, startVertex);
    return p ? skgpu::VertexWriter{p, skia_rs_ganesh_tasks_vertex_writer_byte_size(
                                              vertexCount, vertexSize)}
             : skgpu::VertexWriter{};
}

skgpu::VertexWriter GrMeshDrawTarget::makeVertexWriterAtLeast(
        size_t vertexSize, int minVertexCount, int fallbackVertexCount,
        sk_sp<const GrBuffer>* buffer, int* startVertex, int* actualVertexCount) {
    void* p = this->makeVertexSpaceAtLeast(vertexSize, minVertexCount, fallbackVertexCount,
                                           buffer, startVertex, actualVertexCount);
    return p ? skgpu::VertexWriter{p, skia_rs_ganesh_tasks_vertex_writer_byte_size(
                                              *actualVertexCount, vertexSize)}
             : skgpu::VertexWriter{};
}

// ============================================================================
// 5. GrDrawingManager
// ============================================================================

GrDrawingManager::GrDrawingManager(GrRecordingContext* rContext,
                                   const PathRendererChain::Options& optionsForPathRendererChain,
                                   bool reduceOpsTaskSplitting)
        : fContext(rContext)
        , fOptionsForPathRendererChain(optionsForPathRendererChain)
        , fPathRendererChain(nullptr)
        , fSoftwarePathRenderer(nullptr)
        , fReduceOpsTaskSplitting(reduceOpsTaskSplitting) {}

GrDrawingManager::~GrDrawingManager() {
    this->closeAllTasks();
    this->removeRenderTasks();
}

bool GrDrawingManager::wasAbandoned() const {
    return fContext->abandoned();
}

void GrDrawingManager::freeGpuResources() {
    for (int i = fOnFlushCBObjects.size() - 1; i >= 0; --i) {
        if (!fOnFlushCBObjects[i]->retainOnFreeGpuResources()) {
            fOnFlushCBObjects.removeShuffle(i);
        }
    }

    fPathRendererChain = nullptr;
    fSoftwarePathRenderer = nullptr;
}

GrDirectContext::FlushResult GrDrawingManager::flush(SkSpan<GrSurfaceProxy*> proxies,
                                                     SkSurfaces::BackendSurfaceAccess access,
                                                     const GrFlushInfo& info,
                                                     const skgpu::MutableTextureState* newState) {
    GR_CREATE_TRACE_MARKER_CONTEXT("GrDrawingManager", "flush", fContext);

    if (fFlushing || this->wasAbandoned()) {
        GrDirectContextPriv::CallFlushInfoFailureProcs(info);
        return {false, GrSemaphoresSubmitted::kNo};
    }

    SkDEBUGCODE(this->validate());

    if (skia_rs_ganesh_tasks_can_short_circuit_flush(
                proxies.empty(),
                info.fNumSemaphores,
                info.fFinishedProc != nullptr,
                info.fFinishedWithStatsProc != nullptr,
                access == SkSurfaces::BackendSurfaceAccess::kNoAccess,
                newState != nullptr)) {
        bool allUnused = std::all_of(proxies.begin(), proxies.end(), [&](GrSurfaceProxy* proxy) {
            bool used = std::any_of(fDAG.begin(), fDAG.end(), [&](auto& task) {
                return task && task->isUsed(proxy);
            });
            return !used;
        });
        if (allUnused) {
            if (info.fSubmittedProc) {
                info.fSubmittedProc(info.fSubmittedContext, true);
            }
            return {true, GrSemaphoresSubmitted::kNo};
        }
    }

    auto dContext = fContext->asDirectContext();
    SkASSERT(dContext);
    dContext->priv().clientMappedBufferManager()->process();

    GrGpu* gpu = dContext->priv().getGpu();
    SkASSERT(gpu);

    fFlushing = true;

    auto resourceProvider = dContext->priv().resourceProvider();
    auto resourceCache = dContext->priv().getResourceCache();

    this->closeAllTasks();
    fActiveOpsTask = nullptr;

    this->sortTasks();

    if (!fCpuBufferCache) {
        int maxCachedBuffers = skia_rs_ganesh_tasks_cpu_buffer_cache_max_buffers(
                fContext->priv().caps()->preferClientSideDynamicBuffers());
        fCpuBufferCache = GrBufferAllocPool::CpuBufferCache::Make(maxCachedBuffers);
    }

    GrOpFlushState flushState(gpu, resourceProvider, &fTokenTracker, fCpuBufferCache);

    std::optional<GrTimerQuery> timerQuery;
    if (info.fFinishedWithStatsProc && (info.fGpuStatsFlags & skgpu::GpuStatsFlags::kElapsedTime)) {
        timerQuery = gpu->startTimerQuery();
    }
    GrOnFlushResourceProvider onFlushProvider(this);

    bool preFlushSuccessful = true;
    for (GrOnFlushCallbackObject* onFlushCBObject : fOnFlushCBObjects) {
        preFlushSuccessful &= onFlushCBObject->preFlush(&onFlushProvider);
    }

    GrRenderTask::ExecutionResult executionResult{false, false};
    [[maybe_unused]] bool onlyPromiseInstantiationFailed = false;

    if (preFlushSuccessful) {
        bool usingReorderedDAG = false;
        GrResourceAllocator resourceAllocator(dContext);
        if (fReduceOpsTaskSplitting) {
            usingReorderedDAG = this->reorderTasks(&resourceAllocator);
            if (!usingReorderedDAG) {
                resourceAllocator.reset();
            }
        }

        if (!resourceAllocator.failedInstantiation()) {
            if (!usingReorderedDAG) {
                for (const auto& task : fDAG) {
                    SkASSERT(task);
                    task->gatherProxyIntervals(&resourceAllocator);
                }
                resourceAllocator.planAssignment();
            }
            resourceAllocator.assign();
        }

        if (!resourceAllocator.failedInstantiation()) {
            executionResult = this->executeRenderTasks(&flushState);
        } else {
            onlyPromiseInstantiationFailed = resourceAllocator.failedOnlyPromiseInstantiation();
        }
    }
    this->removeRenderTasks();

    if (!executionResult.fAllTasksSuccessful) {
        fContext->priv().threadSafeCache()->dropUniqueRefs(/*resourceCache=*/nullptr);
        for (GrOnFlushCallbackObject* onFlushCBObject : fOnFlushCBObjects) {
            onFlushCBObject->onFlushFailed();
        }
    }

#if !defined(SK_LEGACY_FLUSH_FAILURE)
    SkASSERT(!onlyPromiseInstantiationFailed || !executionResult.fAnyTaskExecuted);
    if (skia_rs_ganesh_tasks_should_abandon_on_flush_failure(
                executionResult.fAllTasksSuccessful, onlyPromiseInstantiationFailed)) {
        for (GrOnFlushCallbackObject* onFlushCBObject : fOnFlushCBObjects) {
            onFlushCBObject->postFlush(fTokenTracker.nextFlushToken());
        }
        fFlushing = false;

        if (timerQuery) {
            gpu->endTimerQuery(*timerQuery);
        }

        flushState.abandon();
        if (gpu->isDeviceLost()) {
            dContext->abandonContext();
        } else {
            dContext->releaseResourcesAndAbandonContext();
        }

        GrDirectContextPriv::CallFlushInfoFailureProcs(info);
        return {false, GrSemaphoresSubmitted::kNo};
    }
#endif

    GrDirectContext::FlushResult flushResult = gpu->executeFlushInfo(proxies, access, info,
                                                                     std::move(timerQuery),
                                                                     newState);

    bool cachePurgeNeeded = executionResult.fAnyTaskExecuted;
    if (cachePurgeNeeded) {
        resourceCache->purgeAsNeeded();
        cachePurgeNeeded = false;
    }
    for (GrOnFlushCallbackObject* onFlushCBObject : fOnFlushCBObjects) {
        onFlushCBObject->postFlush(fTokenTracker.nextFlushToken());
        cachePurgeNeeded = true;
    }
    if (cachePurgeNeeded) {
        resourceCache->purgeAsNeeded();
    }
    fFlushing = false;
#if !defined(SK_LEGACY_FLUSH_FAILURE)
    SkASSERT(executionResult.fAllTasksSuccessful || onlyPromiseInstantiationFailed);
#endif
    return {executionResult.fAllTasksSuccessful && flushResult.fSuccess, flushResult.fSubmitted};
}

bool GrDrawingManager::submitToGpu() {
    if (fFlushing || this->wasAbandoned()) {
        return false;
    }

    auto direct = fContext->asDirectContext();
    if (!direct) {
        return false;
    }
    GrGpu* gpu = direct->priv().getGpu();
    return gpu->submitToGpu();
}

GrRenderTask::ExecutionResult GrDrawingManager::executeRenderTasks(GrOpFlushState* flushState) {
    for (const auto& renderTask : fDAG) {
        if (!renderTask || !renderTask->isInstantiated()) {
            continue;
        }
        SkASSERT(renderTask->deferredProxiesAreInstantiated());

        if (!renderTask->prepare(flushState)) {
            flushState->reset();
            return {false, false};
        }
    }

    if (!flushState->preExecuteDraws()) {
        flushState->reset();
        return {false, false};
    }

    int numRenderTasksExecuted = 0;
    GrRenderTask::ExecutionResult result;
    for (const auto& renderTask : fDAG) {
        SkASSERT(renderTask);
        if (!renderTask->isInstantiated()) {
            continue;
        }

        GrRenderTask::ExecutionResult taskResult = renderTask->execute(flushState);
        result.accum(taskResult);
#if !defined(SK_LEGACY_FLUSH_FAILURE)
        if (!taskResult.fAllTasksSuccessful) {
            flushState->abort();
            break;
        }
#endif

        ++numRenderTasksExecuted;
        if (skia_rs_ganesh_tasks_should_submit_mid_flush(
                    numRenderTasksExecuted,
                    flushState->gpu()->getCurrentSubmitRenderPassCount())) {
            bool success = flushState->gpu()->submitToGpu();
            result.fAllTasksSuccessful &= success;
            numRenderTasksExecuted = 0;
            if (!success) {
                flushState->abort();
                break;
            }
        }
    }

    SkASSERT(!flushState->opsRenderPass());
    SkASSERT(fTokenTracker.nextDrawToken() == fTokenTracker.nextFlushToken());

    flushState->reset();

    return result;
}

void GrDrawingManager::removeRenderTasks() {
    for (const auto& task : fDAG) {
        SkASSERT(task);
        if (!task->unique() || task->requiresExplicitCleanup()) {
            task->endFlush(this);
        }
        task->disown(this);
    }
    fDAG.clear();
    fReorderBlockerTaskIndices.clear();
    fLastRenderTasks.reset();
}

void GrDrawingManager::sortTasks() {
    struct SortCtx {
        GrDrawingManager* self;
    } sortCtx{this};

    auto partCb = [](void* rawCtx, size_t start, size_t end,
                     bool /*hasTrailingBlocker*/, size_t /*trailingBlocker*/) {
        auto* dm = static_cast<SortCtx*>(rawCtx)->self;
        SkSpan<sk_sp<GrRenderTask>> span(dm->fDAG.begin() + start, end - start);

        SkASSERT(std::none_of(span.begin(), span.end(), [](const auto& t) {
            return t->blocksReordering();
        }));
        SkASSERT(span.data() + span.size() == dm->fDAG.end() ||
                 dm->fDAG[end]->blocksReordering());

#if defined(SK_DEBUG)
        for (const auto& node : span) {
            SkASSERT(!GrRenderTask::TopoSortTraits::IsTempMarked(node.get()));
            SkASSERT(!GrRenderTask::TopoSortTraits::WasOutput(node.get()));
        }
        auto check = [&](const GrRenderTask* task, auto&& check) -> void {
            SkASSERT(GrRenderTask::TopoSortTraits::WasOutput(task) ||
                     std::any_of(span.begin(), span.end(), [task](const auto& n) {
                         return n.get() == task;
                     }));
            for (int k = 0; k < task->fDependencies.size(); ++k) {
                check(task->fDependencies[k], check);
            }
        };
        for (const auto& node : span) {
            check(node.get(), check);
        }
#endif

        const size_t n = span.size();
        if (n == 0) {
            return;
        }

        struct SpanCtx {
            SkSpan<sk_sp<GrRenderTask>> span;
        } spanCtx{span};

        auto depCountCb = [](void* rawSpanCtx, size_t nodeIdx) -> size_t {
            auto* s = static_cast<SpanCtx*>(rawSpanCtx);
            return static_cast<size_t>(
                    GrRenderTask::TopoSortTraits::NumDependencies(s->span[nodeIdx].get()));
        };
        auto depGetCb = [](void* rawSpanCtx, size_t nodeIdx, size_t depPos) -> size_t {
            auto* s = static_cast<SpanCtx*>(rawSpanCtx);
            GrRenderTask* dep = GrRenderTask::TopoSortTraits::Dependency(
                    s->span[nodeIdx].get(), static_cast<int>(depPos));
            if (GrRenderTask::TopoSortTraits::WasOutput(dep)) {
                return SIZE_MAX;
            }
            for (size_t k = 0; k < s->span.size(); ++k) {
                if (s->span[k].get() == dep) {
                    return k;
                }
            }
            return SIZE_MAX;
        };

        std::vector<uint32_t> assigned(n);
        std::vector<size_t> order(n);
        bool sorted = skia_rs_ganesh_tasks_topo_sort_partition(
                n, static_cast<uint32_t>(start), depCountCb, depGetCb, &spanCtx,
                assigned.data(), order.data());

        // Apply Output indices & kWasOutput_Flag to each task in the span, then reorder in-place.
        for (size_t k = 0; k < n; ++k) {
            GrRenderTask::TopoSortTraits::Output(span[k].get(), assigned[k]);
        }
        for (uint32_t k = 0; k < static_cast<uint32_t>(n); ++k) {
            for (uint32_t correctIndex =
                         GrRenderTask::TopoSortTraits::GetIndex(span[k].get()) -
                         static_cast<uint32_t>(start);
                 correctIndex != k;
                 correctIndex = GrRenderTask::TopoSortTraits::GetIndex(span[k].get()) -
                                static_cast<uint32_t>(start)) {
                span[k].swap(span[correctIndex]);
            }
        }

        if (!sorted) {
            SkDEBUGFAIL("Render task topo sort failed.");
        }

#ifdef SK_DEBUG
        if (sorted && !span.empty()) {
            auto prevOpsTask = span[0]->asOpsTask();
            for (size_t j = 1; j < span.size(); ++j) {
                auto curOpsTask = span[j]->asOpsTask();
                if (prevOpsTask && curOpsTask) {
                    SkASSERT(!prevOpsTask->canMerge(curOpsTask));
                }
                prevOpsTask = curOpsTask;
            }
        }
#endif
    };

    skia_rs_ganesh_tasks_compute_dag_partitions(
            SkToSizeT(fDAG.size()),
            fReorderBlockerTaskIndices.data(),
            fReorderBlockerTaskIndices.size(),
            partCb,
            &sortCtx);
}

template <typename T>
static void reorder_array_by_llist(const SkTInternalLList<T>& llist, TArray<sk_sp<T>>* array) {
    int i = 0;
    for (T* t : llist) {
        [[maybe_unused]] T* old = array->at(i).release();
        array->at(i++).reset(t);
    }
    SkASSERT(i == array->size());
}

bool GrDrawingManager::reorderTasks(GrResourceAllocator* resourceAllocator) {
    SkASSERT(fReduceOpsTaskSplitting);

    struct ReorderCtx {
        GrDrawingManager* self;
        bool clustered;
        SkTInternalLList<GrRenderTask> llist;
    } reorderCtx{this, false, {}};

    auto partCb = [](void* rawCtx, size_t start, size_t end,
                     bool hasTrailingBlocker, size_t trailingBlocker) {
        auto* ctx = static_cast<ReorderCtx*>(rawCtx);
        auto* dm = ctx->self;
        SkSpan<const sk_sp<GrRenderTask>> span(dm->fDAG.begin() + start, end - start);
        SkASSERT(std::none_of(span.begin(), span.end(), [](const auto& t) {
            return t->blocksReordering();
        }));

        SkTInternalLList<GrRenderTask> subllist;
        if (GrClusterRenderTasks(span, &subllist)) {
            ctx->clustered = true;
        }
        if (hasTrailingBlocker) {
            SkASSERT(dm->fDAG[trailingBlocker]->blocksReordering());
            subllist.addToTail(dm->fDAG[trailingBlocker].get());
        }
        ctx->llist.concat(std::move(subllist));
    };

    skia_rs_ganesh_tasks_compute_dag_partitions(
            SkToSizeT(fDAG.size()),
            fReorderBlockerTaskIndices.data(),
            fReorderBlockerTaskIndices.size(),
            partCb,
            &reorderCtx);

    if (!reorderCtx.clustered) {
        return false;
    }

    for (GrRenderTask* task : reorderCtx.llist) {
        task->gatherProxyIntervals(resourceAllocator);
    }
    if (!resourceAllocator->planAssignment()) {
        return false;
    }
    if (!resourceAllocator->makeBudgetHeadroom()) {
        auto dContext = fContext->asDirectContext();
        SkASSERT(dContext);
        dContext->priv().getGpu()->stats()->incNumReorderedDAGsOverBudget();
        return false;
    }
    reorder_array_by_llist(reorderCtx.llist, &fDAG);

    int newCount = 0;
    for (int i = 0; i < fDAG.size(); i++) {
        sk_sp<GrRenderTask>& task = fDAG[i];
        if (auto opsTask = task->asOpsTask()) {
            size_t remaining = fDAG.size() - i - 1;
            SkSpan<sk_sp<GrRenderTask>> nextTasks{fDAG.end() - remaining, remaining};
            int removeCount = opsTask->mergeFrom(nextTasks);
            for (const auto& removed : nextTasks.first(removeCount)) {
                removed->disown(this);
            }
            i += removeCount;
        }
        fDAG[newCount++] = std::move(task);
    }
    fDAG.resize_back(newCount);
    return true;
}

void GrDrawingManager::closeAllTasks() {
    for (auto& task : fDAG) {
        if (task) {
            task->makeClosed(fContext);
        }
    }
}

GrRenderTask* GrDrawingManager::insertTaskBeforeLast(sk_sp<GrRenderTask> task) {
    if (!task) {
        return nullptr;
    }
    if (fDAG.empty()) {
        return fDAG.push_back(std::move(task)).get();
    }
    skia_rs_ganesh_tasks_adjust_blockers_on_insert_before_last(
            SkToSizeT(fDAG.size()),
            fReorderBlockerTaskIndices.data(),
            fReorderBlockerTaskIndices.size());
    fDAG.push_back(std::move(task));
    auto& penultimate = fDAG.fromBack(1);
    fDAG.back().swap(penultimate);
    return penultimate.get();
}

GrRenderTask* GrDrawingManager::appendTask(sk_sp<GrRenderTask> task) {
    if (!task) {
        return nullptr;
    }
    if (task->blocksReordering()) {
        fReorderBlockerTaskIndices.push_back(fDAG.size());
    }
    return fDAG.push_back(std::move(task)).get();
}

static void resolve_and_mipmap(GrGpu* gpu, GrSurfaceProxy* proxy) {
    GrRenderTargetProxy* rtProxy =
            (proxy->isInstantiated() && proxy->requiresManualMSAAResolve())
                    ? proxy->asRenderTargetProxy()
                    : nullptr;
    SkASSERT(!proxy->isInstantiated() || !proxy->requiresManualMSAAResolve() || rtProxy);
    GrTextureProxy* textureProxy = proxy->isInstantiated() ? proxy->asTextureProxy() : nullptr;

    FfiResolveAndMipmapPlan plan{};
    skia_rs_ganesh_tasks_plan_resolve_and_mipmap(
            proxy->isInstantiated(),
            proxy->requiresManualMSAAResolve(),
            rtProxy && rtProxy->isMSAADirty(),
            textureProxy != nullptr,
            textureProxy && textureProxy->mipmapsAreDirty(),
            &plan);

    if (plan.resolve_msaa) {
        SkASSERT(rtProxy->peekRenderTarget());
        gpu->resolveRenderTarget(rtProxy->peekRenderTarget(), rtProxy->msaaDirtyRect());
        gpu->submitToGpu();
        rtProxy->markMSAAResolved();
    }
    if (plan.regenerate_mipmaps) {
        SkASSERT(textureProxy->peekTexture());
        if (gpu->regenerateMipMapLevels(textureProxy->peekTexture())) {
            textureProxy->markMipmapsClean();
        }
    }
}

GrDirectContext::FlushResult GrDrawingManager::flushSurfaces(
        SkSpan<GrSurfaceProxy*> proxies,
        SkSurfaces::BackendSurfaceAccess access,
        const GrFlushInfo& info,
        const skgpu::MutableTextureState* newState) {
    if (this->wasAbandoned()) {
        GrDirectContextPriv::CallFlushInfoFailureProcs(info);
        return {false, GrSemaphoresSubmitted::kNo};
    }
    SkDEBUGCODE(this->validate());

    auto direct = fContext->asDirectContext();
    SkASSERT(direct);
    GrGpu* gpu = direct->priv().getGpu();
    SkASSERT(gpu);

    GrDirectContext::FlushResult result = this->flush(proxies, access, info, newState);
    if (direct->abandoned()) {
        return result;
    }
    if (result.fSuccess) {
        for (GrSurfaceProxy* proxy : proxies) {
            resolve_and_mipmap(gpu, proxy);
        }
    }

    SkDEBUGCODE(this->validate());

    return result;
}

void GrDrawingManager::addOnFlushCallbackObject(GrOnFlushCallbackObject* onFlushCBObject) {
    fOnFlushCBObjects.push_back(onFlushCBObject);
}

#if defined(GPU_TEST_UTILS)
void GrDrawingManager::testingOnly_removeOnFlushCallbackObject(GrOnFlushCallbackObject* cb) {
    int n = std::find(fOnFlushCBObjects.begin(), fOnFlushCBObjects.end(), cb) -
            fOnFlushCBObjects.begin();
    SkASSERT(n < fOnFlushCBObjects.size());
    fOnFlushCBObjects.removeShuffle(n);
}
#endif

void GrDrawingManager::setLastRenderTask(const GrSurfaceProxy* proxy, GrRenderTask* task) {
#ifdef SK_DEBUG
    if (auto prior = this->getLastRenderTask(proxy)) {
        SkASSERT(prior->isClosed() || prior == task);
    }
#endif
    uint32_t key = proxy->uniqueID().asUInt();
    if (task) {
        fLastRenderTasks.set(key, task);
    } else if (fLastRenderTasks.find(key)) {
        fLastRenderTasks.remove(key);
    }
}

GrRenderTask* GrDrawingManager::getLastRenderTask(const GrSurfaceProxy* proxy) const {
    auto entry = fLastRenderTasks.find(proxy->uniqueID().asUInt());
    return entry ? *entry : nullptr;
}

skgpu::ganesh::OpsTask* GrDrawingManager::getLastOpsTask(const GrSurfaceProxy* proxy) const {
    GrRenderTask* task = this->getLastRenderTask(proxy);
    return task ? task->asOpsTask() : nullptr;
}

void GrDrawingManager::moveRenderTasksToDDL(GrDeferredDisplayList* ddl) {
    SkDEBUGCODE(this->validate());

    this->closeAllTasks();
    fActiveOpsTask = nullptr;

    this->sortTasks();

    fDAG.swap(ddl->fRenderTasks);
    SkASSERT(fDAG.empty());
    fReorderBlockerTaskIndices.clear();

    for (auto& renderTask : ddl->fRenderTasks) {
        renderTask->disown(this);
        renderTask->prePrepare(fContext);
    }

    ddl->fArenas = std::move(fContext->priv().detachArenas());

    fContext->priv().detachProgramData(&ddl->fProgramData);

    SkDEBUGCODE(this->validate());
}

void GrDrawingManager::createDDLTask(sk_sp<const GrDeferredDisplayList> ddl,
                                     sk_sp<GrRenderTargetProxy> newDest) {
    SkDEBUGCODE(this->validate());

    if (fActiveOpsTask) {
        fActiveOpsTask->makeClosed(fContext);
        fActiveOpsTask = nullptr;
    }

    bool msaaDirty = ddl->priv().targetProxy()->isMSAADirty();
    int32_t dirtyRect4[4] = {0, 0, 0, 0};
    if (msaaDirty) {
        SkIRect r = ddl->priv().targetProxy()->msaaDirtyRect();
        dirtyRect4[0] = r.fLeft;
        dirtyRect4[1] = r.fTop;
        dirtyRect4[2] = r.fRight;
        dirtyRect4[3] = r.fBottom;
    }
    GrTextureProxy* newTextureProxy = newDest->asTextureProxy();

    FfiDdlReplayTargetDirtyPlan dirtyPlan{};
    skia_rs_ganesh_tasks_plan_ddl_replay_target_dirty(
            msaaDirty,
            ddl->characterization().origin() == kBottomLeft_GrSurfaceOrigin,
            ddl->priv().targetProxy()->backingStoreDimensions().height(),
            dirtyRect4,
            newTextureProxy && skgpu::Mipmapped::kYes == newTextureProxy->mipmapped(),
            &dirtyPlan);

    if (dirtyPlan.mark_msaa_dirty) {
        newDest->markMSAADirty(SkIRect::MakeLTRB(
                dirtyPlan.native_msaa_dirty_rect[0],
                dirtyPlan.native_msaa_dirty_rect[1],
                dirtyPlan.native_msaa_dirty_rect[2],
                dirtyPlan.native_msaa_dirty_rect[3]));
    }
    if (dirtyPlan.mark_mipmaps_dirty) {
        newTextureProxy->markMipmapsDirty();
    }

    ddl->fLazyProxyData->fReplayDest = newDest.get();

    SkDEBUGCODE(auto ddlTask =) this->appendTask(sk_make_sp<GrDDLTask>(this,
                                                                       std::move(newDest),
                                                                       std::move(ddl)));
    SkASSERT(ddlTask->isClosed());

    SkDEBUGCODE(this->validate());
}

#ifdef SK_DEBUG
void GrDrawingManager::validate() const {
    std::vector<FfiDagTaskValidateInfo> infos(fDAG.size());
    for (int i = 0; i < fDAG.size(); ++i) {
        GrRenderTask* t = fDAG[i].get();
        infos[i].is_active_ops_task = (fActiveOpsTask == t);
        infos[i].is_closed = t->isClosed();
        infos[i].is_active_resolve_task =
                (fActiveOpsTask && fActiveOpsTask->fTextureResolveTask == t);
        infos[i].is_atlas = t->isSetFlag(GrRenderTask::kAtlas_Flag);
    }
    SkAssertResult(skia_rs_ganesh_tasks_validate_dag_state(
            fActiveOpsTask != nullptr, infos.data(), infos.size()));
}
#endif

void GrDrawingManager::closeActiveOpsTask() {
    if (fActiveOpsTask) {
        fActiveOpsTask->makeClosed(fContext);
        fActiveOpsTask = nullptr;
    }
}

sk_sp<skgpu::ganesh::OpsTask> GrDrawingManager::newOpsTask(GrSurfaceProxyView surfaceView,
                                                           sk_sp<GrArenas> arenas) {
    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);

    this->closeActiveOpsTask();

    sk_sp<skgpu::ganesh::OpsTask> opsTask(new skgpu::ganesh::OpsTask(
            this, std::move(surfaceView), fContext->priv().auditTrail(), std::move(arenas)));

    SkASSERT(this->getLastRenderTask(opsTask->target(0)) == opsTask.get());

    this->appendTask(opsTask);

    fActiveOpsTask = opsTask.get();

    SkDEBUGCODE(this->validate());
    return opsTask;
}

void GrDrawingManager::addAtlasTask(sk_sp<GrRenderTask> atlasTask,
                                    GrRenderTask* previousAtlasTask) {
    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);

    if (previousAtlasTask) {
        previousAtlasTask->makeClosed(fContext);
        for (GrRenderTask* previousAtlasUser : previousAtlasTask->dependents()) {
            atlasTask->addDependency(previousAtlasUser);
            previousAtlasUser->makeClosed(fContext);
            if (previousAtlasUser == fActiveOpsTask) {
                fActiveOpsTask = nullptr;
            }
        }
    }

    atlasTask->setFlag(GrRenderTask::kAtlas_Flag);
    this->insertTaskBeforeLast(std::move(atlasTask));

    SkDEBUGCODE(this->validate());
}

GrTextureResolveRenderTask* GrDrawingManager::newTextureResolveRenderTaskBefore(
        const GrCaps&) {
    GrRenderTask* task = this->insertTaskBeforeLast(sk_make_sp<GrTextureResolveRenderTask>());
    return static_cast<GrTextureResolveRenderTask*>(task);
}

void GrDrawingManager::newTextureResolveRenderTask(sk_sp<GrSurfaceProxy> proxy,
                                                   GrSurfaceProxy::ResolveFlags flags,
                                                   const GrCaps& caps) {
    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);

    bool requiresManual = proxy->requiresManualMSAAResolve();
    GrRenderTask* lastTask = requiresManual ? this->getLastRenderTask(proxy.get()) : nullptr;
    bool msaaDirty = requiresManual && proxy->asRenderTargetProxy()->isMSAADirty();

    if (!skia_rs_ganesh_tasks_should_create_texture_resolve_task(
                requiresManual,
                msaaDirty,
                lastTask != nullptr,
                lastTask && lastTask->isClosed())) {
        SkDEBUGCODE(this->validate());
        return;
    }

    this->closeActiveOpsTask();

    auto resolveTask = sk_make_sp<GrTextureResolveRenderTask>();
    resolveTask->addProxy(this, std::move(proxy), flags, caps);

    auto task = this->appendTask(std::move(resolveTask));
    task->makeClosed(fContext);

    SkASSERT(!fActiveOpsTask);
    SkDEBUGCODE(this->validate());
}

void GrDrawingManager::newWaitRenderTask(const sk_sp<GrSurfaceProxy>& proxy,
                                         std::unique_ptr<std::unique_ptr<GrSemaphore>[]> semaphores,
                                         int numSemaphores) {
    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);

    sk_sp<GrWaitRenderTask> waitTask = sk_make_sp<GrWaitRenderTask>(GrSurfaceProxyView(proxy),
                                                                    std::move(semaphores),
                                                                    numSemaphores);

    int32_t placement = skia_rs_ganesh_tasks_plan_wait_task_placement(
            fActiveOpsTask != nullptr,
            fActiveOpsTask && (fActiveOpsTask->target(0) == proxy.get()));

    if (placement == 0) {
        SkASSERT(this->getLastRenderTask(proxy.get()) == fActiveOpsTask);
        this->insertTaskBeforeLast(waitTask);
        waitTask->addDependenciesFromOtherTask(fActiveOpsTask);
        fActiveOpsTask->addDependency(waitTask.get());
    } else {
        if (GrRenderTask* lastTask = this->getLastRenderTask(proxy.get())) {
            waitTask->addDependency(lastTask);
        }
        this->setLastRenderTask(proxy.get(), waitTask.get());
        this->closeActiveOpsTask();
        this->appendTask(waitTask);
    }
    waitTask->makeClosed(fContext);

    SkDEBUGCODE(this->validate());
}

sk_sp<GrTransferFromRenderTask> GrDrawingManager::newTransferFromRenderTask(
        const sk_sp<GrSurfaceProxy>& srcProxy,
        const SkIRect& srcRect,
        GrColorType surfaceColorType,
        GrColorType dstColorType,
        sk_sp<GrGpuBuffer> dstBuffer,
        size_t dstOffset) {
    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);
    this->closeActiveOpsTask();

    sk_sp<GrTransferFromRenderTask> task = sk_make_sp<GrTransferFromRenderTask>(
            srcProxy, srcRect, surfaceColorType, dstColorType,
            std::move(dstBuffer), dstOffset);
    SkAssertResult(this->appendTask(task) == task.get());

    const GrCaps& caps = *fContext->priv().caps();
    task->addDependency(
            this, srcProxy.get(), skgpu::Mipmapped::kNo, GrTextureResolveManager(this), caps);
    task->makeClosed(fContext);

    SkASSERT(!fActiveOpsTask);
    SkDEBUGCODE(this->validate());

    return task;
}

void GrDrawingManager::newBufferTransferTask(sk_sp<GrGpuBuffer> src,
                                             size_t srcOffset,
                                             sk_sp<GrGpuBuffer> dst,
                                             size_t dstOffset,
                                             size_t size) {
    SkASSERT(src);
    SkASSERT(dst);
    SkASSERT(srcOffset + size <= src->size());
    SkASSERT(dstOffset + size <= dst->size());
    SkASSERT(src->intendedType() == GrGpuBufferType::kXferCpuToGpu);
    SkASSERT(dst->intendedType() != GrGpuBufferType::kXferCpuToGpu);

    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);

    this->closeActiveOpsTask();

    sk_sp<GrRenderTask> task = GrBufferTransferRenderTask::Make(std::move(src),
                                                                srcOffset,
                                                                std::move(dst),
                                                                dstOffset,
                                                                size);
    SkASSERT(task);

    this->appendTask(task);
    task->makeClosed(fContext);

    SkASSERT(!fActiveOpsTask);
    SkDEBUGCODE(this->validate());
}

void GrDrawingManager::newBufferUpdateTask(sk_sp<SkData> src,
                                           sk_sp<GrGpuBuffer> dst,
                                           size_t dstOffset) {
    SkASSERT(src);
    SkASSERT(dst);
    SkASSERT(dstOffset + src->size() <= dst->size());
    SkASSERT(dst->intendedType() != GrGpuBufferType::kXferCpuToGpu);
    SkASSERT(!dst->isMapped());

    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);

    this->closeActiveOpsTask();

    sk_sp<GrRenderTask> task = GrBufferUpdateRenderTask::Make(std::move(src),
                                                              std::move(dst),
                                                              dstOffset);
    SkASSERT(task);

    this->appendTask(task);
    task->makeClosed(fContext);

    SkASSERT(!fActiveOpsTask);
    SkDEBUGCODE(this->validate());
}

sk_sp<GrRenderTask> GrDrawingManager::newCopyRenderTask(sk_sp<GrSurfaceProxy> dst,
                                                        SkIRect dstRect,
                                                        const sk_sp<GrSurfaceProxy>& src,
                                                        SkIRect srcRect,
                                                        GrSamplerState::Filter filter,
                                                        GrSurfaceOrigin origin) {
    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);

    if (src->framebufferOnly()) {
        return nullptr;
    }

    this->closeActiveOpsTask();

    sk_sp<GrRenderTask> task = GrCopyRenderTask::Make(this,
                                                      std::move(dst),
                                                      dstRect,
                                                      src,
                                                      srcRect,
                                                      filter,
                                                      origin);
    if (!task) {
        return nullptr;
    }

    this->appendTask(task);

    const GrCaps& caps = *fContext->priv().caps();
    task->addDependency(
            this, src.get(), skgpu::Mipmapped::kNo, GrTextureResolveManager(this), caps);
    task->makeClosed(fContext);

    SkASSERT(!fActiveOpsTask);
    SkDEBUGCODE(this->validate());
    return task;
}

bool GrDrawingManager::newWritePixelsTask(sk_sp<GrSurfaceProxy> dst,
                                          SkIRect rect,
                                          GrColorType srcColorType,
                                          GrColorType dstColorType,
                                          const GrMipLevel levels[],
                                          int levelCount) {
    SkDEBUGCODE(this->validate());
    SkASSERT(fContext);

    this->closeActiveOpsTask();

    GrRenderTask* task = this->appendTask(GrWritePixelsTask::Make(this,
                                                                  std::move(dst),
                                                                  rect,
                                                                  srcColorType,
                                                                  dstColorType,
                                                                  levels,
                                                                  levelCount));
    if (!task) {
        return false;
    }

    task->makeClosed(fContext);

    SkASSERT(!fActiveOpsTask);
    SkDEBUGCODE(this->validate());
    return true;
}

skgpu::ganesh::PathRenderer* GrDrawingManager::getPathRenderer(
        const PathRenderer::CanDrawPathArgs& args,
        bool allowSW,
        PathRendererChain::DrawType drawType,
        PathRenderer::StencilSupport* stencilSupport) {
    if (!fPathRendererChain) {
        fPathRendererChain =
                std::make_unique<PathRendererChain>(fContext, fOptionsForPathRendererChain);
    }

    auto pr = fPathRendererChain->getPathRenderer(args, drawType, stencilSupport);
    if (!pr && allowSW) {
        auto swPR = this->getSoftwarePathRenderer();
        if (PathRenderer::CanDrawPath::kNo != swPR->canDrawPath(args)) {
            pr = swPR;
        }
    }

    return pr;
}

skgpu::ganesh::PathRenderer* GrDrawingManager::getSoftwarePathRenderer() {
    if (!fSoftwarePathRenderer) {
        fSoftwarePathRenderer.reset(new skgpu::ganesh::SoftwarePathRenderer(
                fContext->priv().proxyProvider(),
                fOptionsForPathRendererChain.fAllowPathMaskCaching));
    }
    return fSoftwarePathRenderer.get();
}

skgpu::ganesh::AtlasPathRenderer* GrDrawingManager::getAtlasPathRenderer() {
    if (!fPathRendererChain) {
        fPathRendererChain = std::make_unique<PathRendererChain>(fContext,
                                                                 fOptionsForPathRendererChain);
    }
    return fPathRendererChain->getAtlasPathRenderer();
}

skgpu::ganesh::PathRenderer* GrDrawingManager::getTessellationPathRenderer() {
    if (!fPathRendererChain) {
        fPathRendererChain = std::make_unique<PathRendererChain>(fContext,
                                                                 fOptionsForPathRendererChain);
    }
    return fPathRendererChain->getTessellationPathRenderer();
}
