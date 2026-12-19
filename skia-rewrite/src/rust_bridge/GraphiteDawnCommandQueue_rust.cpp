/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (Graphite Dawn CommandBuffer, QueueManager,
// AsyncWait, ErrorChecker):
// Replaces `DawnAsyncWait.cpp`, `DawnErrorChecker.cpp`, `DawnQueueManager.cpp`,
// `DawnCommandBuffer.cpp`.

#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"
#include "src/gpu/graphite/dawn/DawnAsyncWait.h"
#include "src/gpu/graphite/dawn/DawnBuffer.h"
#include "src/gpu/graphite/dawn/DawnCaps.h"
#include "src/gpu/graphite/dawn/DawnCommandBuffer.h"
#include "src/gpu/graphite/dawn/DawnComputePipeline.h"
#include "src/gpu/graphite/dawn/DawnErrorChecker.h"
#include "src/gpu/graphite/dawn/DawnGraphicsPipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphiteUtils.h"
#include "src/gpu/graphite/dawn/DawnQueueManager.h"
#include "src/gpu/graphite/dawn/DawnResourceProvider.h"
#include "src/gpu/graphite/dawn/DawnSampler.h"
#include "src/gpu/graphite/dawn/DawnSharedContext.h"
#include "src/gpu/graphite/dawn/DawnTexture.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/rust_bridge/gen/skia_rs_graphite_dawn.h"

#include "webgpu/webgpu_cpp.h"  // NO_G3_REWRITE

#include <cstdint>
#include <limits>

namespace {

DawnIRect to_rs_irect(const SkIRect& r) { return DawnIRect{r.fLeft, r.fTop, r.fRight, r.fBottom}; }
SkIRect from_rs_irect(const DawnIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

#ifndef SKIA_RS_U_void_anonymous_dawn_log_err_cb_void_const_uint8__a26bc0
#define SKIA_RS_U_void_anonymous_dawn_log_err_cb_void_const_uint8__a26bc0
void dawn_log_err_cb(void*, const uint8_t* msg, size_t len) {
    SKIA_LOG_E("%.*s", static_cast<int>(len), reinterpret_cast<const char*>(msg));
}
#endif

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// 1. DawnAsyncWait
// ============================================================================

DawnAsyncWait::DawnAsyncWait(const DawnSharedContext* sharedContext)
        : fSharedContext(sharedContext), fSignaled(false) {}

bool DawnAsyncWait::yieldAndCheck() const {
    bool signaled = fSignaled.load(std::memory_order_acquire);
    uint8_t decision = skia_rs_graphite_dawn_decide_yield_and_check(
            fSharedContext->hasTick() ? 1 : 0, signaled ? 1 : 0);
    if (decision == 0) {
        return true;
    }
    if (decision == 1) {
        fSharedContext->tick();
        return fSignaled.load(std::memory_order_acquire);
    }
    return signaled;
}

bool DawnAsyncWait::mayBusyWait() const { return fSharedContext->caps()->allowCpuSync(); }

void DawnAsyncWait::busyWait() const {
    SkASSERT(fSharedContext->hasTick());
    while (!this->yieldAndCheck()) {}
}

// ============================================================================
// 2. DawnErrorChecker
// ============================================================================

DawnErrorChecker::DawnErrorChecker(const DawnSharedContext* sharedContext)
        : fArmed(true), fSharedContext(sharedContext) {
    skia_rs_graphite_dawn_push_error_scopes(fSharedContext->device().Get());
}

DawnErrorChecker::~DawnErrorChecker() {
    [[maybe_unused]] auto err = this->popErrorScopes();
    SkASSERT(!fArmed);
    SkASSERT(err == DawnErrorType::kNoError);
}

SkEnumBitMask<DawnErrorType> DawnErrorChecker::popErrorScopes() {
    if (!fArmed) {
        return DawnErrorType::kNoError;
    }
    uint32_t mask = skia_rs_graphite_dawn_pop_error_scopes(
            fSharedContext->instance().Get(),
            fSharedContext->device().Get(),
            &dawn_log_err_cb,
            nullptr);
    fArmed = false;
    return static_cast<DawnErrorType>(mask);
}

// ============================================================================
// 3. DawnQueueManager
// ============================================================================

namespace {
class DawnWorkSubmissionWithFuture final : public GpuWorkSubmission {
public:
    DawnWorkSubmissionWithFuture(std::unique_ptr<CommandBuffer> cmdBuffer,
                                 DawnQueueManager* queueManager,
                                 uint64_t futureId)
            : GpuWorkSubmission(std::move(cmdBuffer), queueManager), fFutureId(futureId) {}

private:
    bool onIsFinished(const SharedContext* sharedContext) override {
        const auto& instance = static_cast<const DawnSharedContext*>(sharedContext)->instance();
        return skia_rs_graphite_dawn_wait_future(instance.Get(), fFutureId, /*timeoutNS=*/0) != 0;
    }

    void onWaitUntilFinished(const SharedContext* sharedContext) override {
        const auto& instance = static_cast<const DawnSharedContext*>(sharedContext)->instance();
        [[maybe_unused]] uint8_t ok = skia_rs_graphite_dawn_wait_future(
                instance.Get(), fFutureId, std::numeric_limits<uint64_t>::max());
        SkASSERT(ok != 0);
    }

    uint64_t fFutureId;
};
}  // namespace

DawnQueueManager::DawnQueueManager(wgpu::Queue queue, const SharedContext* sharedContext)
        : QueueManager(sharedContext), fQueue(std::move(queue)) {}

void DawnQueueManager::tick() const { this->dawnSharedContext()->tick(); }

const DawnSharedContext* DawnQueueManager::dawnSharedContext() const {
    return static_cast<const DawnSharedContext*>(fSharedContext);
}

std::unique_ptr<CommandBuffer> DawnQueueManager::getNewCommandBuffer(
        ResourceProvider* resourceProvider, Protected) {
    return DawnCommandBuffer::Make(dawnSharedContext(),
                                   static_cast<DawnResourceProvider*>(resourceProvider));
}

QueueManager::OutstandingSubmission DawnQueueManager::onSubmitToGpu(const SubmitInfo&) {
    SkASSERT(fCurrentCommandBuffer);
    auto wgpuCmdBuffer =
            static_cast<DawnCommandBuffer*>(fCurrentCommandBuffer.get())->finishEncoding();
    if (!wgpuCmdBuffer) {
        return nullptr;
    }
    uint64_t futureId =
            skia_rs_graphite_dawn_queue_submit_and_track(fQueue.Get(), wgpuCmdBuffer.Get());
    return std::make_unique<DawnWorkSubmissionWithFuture>(
            std::move(fCurrentCommandBuffer), this, futureId);
}

#if defined(GPU_TEST_UTILS)
void DawnQueueManager::startCapture() {}
void DawnQueueManager::stopCapture() {}
#endif

// ============================================================================
// 4. DawnCommandBuffer
// ============================================================================

std::unique_ptr<DawnCommandBuffer> DawnCommandBuffer::Make(
        const DawnSharedContext* sharedContext, DawnResourceProvider* resourceProvider) {
    std::unique_ptr<DawnCommandBuffer> cmdBuffer(
            new DawnCommandBuffer(sharedContext, resourceProvider));
    return cmdBuffer->setNewCommandBufferResources() ? std::move(cmdBuffer) : nullptr;
}

DawnCommandBuffer::DawnCommandBuffer(const DawnSharedContext* sharedContext,
                                     DawnResourceProvider* resourceProvider)
        : CommandBuffer(Protected::kNo)
        , fSharedContext(sharedContext)
        , fResourceProvider(resourceProvider) {}

DawnCommandBuffer::~DawnCommandBuffer() {}

bool DawnCommandBuffer::startStatsQuery(GpuStatsFlags) {
    DawnStatsQueryStartPlan plan{};
    skia_rs_graphite_dawn_plan_stats_query_start(
            fHasStatsQuery ? 1 : 0,
            fSharedContext->caps()->drawBufferCanBeMapped() ? 1 : 0,
            fSharedContext->dawnCaps()->supportsCommandBufferTimestamps() ? 1 : 0,
            &plan);
    if (!plan.allowed) {
        SKIA_LOG_W("startTimerQuery called more than once for the same command buffer.");
        return false;
    }

    wgpu::QuerySet querySet = std::move(fTimestampQuerySet);
    auto buffer = fResourceProvider->findOrCreateDawnBuffer(
            plan.query_buffer_size, BufferType::kQuery, AccessPattern::kHostVisible, "TimerQuery");
    if (!buffer) {
        SKIA_LOG_W("Failed to create buffer for resolving results, timer query will not be reported.");
        return false;
    }
    sk_sp<DawnBuffer> xferBuffer;
    if (plan.needs_xfer_buffer) {
        xferBuffer = fResourceProvider->findOrCreateDawnBuffer(plan.query_buffer_size,
                                                               BufferType::kXferGpuToCpu,
                                                               AccessPattern::kHostVisible,
                                                               "TimerQueryXfer");
        if (!xferBuffer) {
            SKIA_LOG_W("Failed to create buffer for transferring timestamp results.");
            return false;
        }
    }
    if (!querySet) {
        void* raw = skia_rs_graphite_dawn_create_timestamp_query_set(
                fSharedContext->device().Get());
        if (!raw) {
            SKIA_LOG_W("Failed to create query set, timer query will not be reported.");
            return false;
        }
        querySet = wgpu::QuerySet::Acquire(static_cast<WGPUQuerySet>(raw));
    }

    fTimestampQuerySet = std::move(querySet);
    fTimestampQueryBuffer = std::move(buffer);
    fTimestampQueryXferBuffer = std::move(xferBuffer);

    if (plan.write_cb_timestamp_begin) {
        fCommandEncoder.WriteTimestamp(fTimestampQuerySet, 0);
    } else if (plan.reset_wrote_first_pass) {
        fWroteFirstPassTimestamps = false;
    }
    fHasStatsQuery = true;
    return true;
}

void DawnCommandBuffer::endStatsQuery(GpuStatsFlags) {
    SkASSERT(fTimestampQuerySet && fTimestampQueryBuffer);
    SkiaRsDawnEndStatsFlags flags{};
    skia_rs_graphite_dawn_end_stats_query(
            fCommandEncoder.Get(),
            fTimestampQuerySet.Get(),
            fTimestampQueryBuffer->dawnBuffer().Get(),
            fTimestampQueryXferBuffer ? fTimestampQueryXferBuffer->dawnBuffer().Get() : nullptr,
            fTimestampQueryBuffer->size(),
            fSharedContext->dawnCaps()->supportsCommandBufferTimestamps() ? 1 : 0,
            fWroteFirstPassTimestamps ? 1 : 0,
            fSharedContext->caps()->bufferMapsAreAsync() ? 1 : 0,
            &flags);
    if (flags.abort_no_passes) {
        fTimestampQueryBuffer = nullptr;
        fTimestampQueryXferBuffer = nullptr;
        return;
    }
    if (flags.reset_query_buf) {
        fTimestampQueryBuffer.reset();
    }
    if (flags.queue_async_map) {
        sk_sp<Buffer> buf =
                fTimestampQueryXferBuffer ? fTimestampQueryXferBuffer : fTimestampQueryBuffer;
        this->addBuffersToAsyncMapOnSubmit({&buf, 1});
    }
}

std::optional<GpuStats> DawnCommandBuffer::gpuStats() {
    auto& buffer = fTimestampQueryXferBuffer ? fTimestampQueryXferBuffer : fTimestampQueryBuffer;
    if (!buffer || (fSharedContext->caps()->bufferMapsAreAsync() && !buffer->isMapped())) {
        return {};
    }
    uint64_t* results = static_cast<uint64_t*>(buffer->map());
    if (!results) {
        SKIA_LOG_W("Failed to get timer query results because buffer couldn't be mapped.");
        return {};
    }
    uint64_t elapsed = 0;
    if (!skia_rs_graphite_dawn_compute_elapsed_time(
                results[0], SK_UNSAFE_TODO(results[1]), &elapsed)) {
        return {};
    }
    GpuStats stats;
    stats.elapsedTime = elapsed;
    return stats;
}

wgpu::CommandBuffer DawnCommandBuffer::finishEncoding() {
    SkASSERT(fCommandEncoder);
    wgpu::CommandBuffer cmdBuffer = fCommandEncoder.Finish();
    fCommandEncoder = nullptr;
    fResourceProvider->releasePendingIntrinsicBuffers();
    return cmdBuffer;
}

void DawnCommandBuffer::onResetCommandBuffer() {
    fActiveGraphicsPipeline = nullptr;
    fActiveRenderPassEncoder = nullptr;
    fActiveComputePassEncoder = nullptr;
    fCommandEncoder = nullptr;
    for (auto& slot : fBoundUniforms) {
        slot = {};
    }
    fBoundStorageFallbackTexture = nullptr;
    fBoundUniformBuffersDirty = true;
    if (fTimestampQueryBuffer && fTimestampQueryBuffer->isUnmappable()) {
        fTimestampQueryBuffer->unmap();
    }
    if (fTimestampQueryXferBuffer && fTimestampQueryXferBuffer->isUnmappable()) {
        fTimestampQueryXferBuffer->unmap();
    }
    fTimestampQueryBuffer = {};
    fTimestampQueryXferBuffer = {};
    fWroteFirstPassTimestamps = false;
    fHasStatsQuery = false;
}

bool DawnCommandBuffer::setNewCommandBufferResources() {
    SkASSERT(!fCommandEncoder);
    fCommandEncoder = fSharedContext->device().CreateCommandEncoder();
    SkASSERT(fCommandEncoder);
    return true;
}

const DawnSampler* DawnCommandBuffer::getSampler(
        const DrawPassCommands::BindTexturesAndSamplers& command, int32_t index) {
    auto desc = SK_UNSAFE_TODO(command.fSamplers[index]);
    if (desc.isImmutable()) {
        const DawnSampler* immutableSampler = fActiveGraphicsPipeline->immutableSampler(index);
        if (immutableSampler) {
            this->trackResource(sk_ref_sp<Sampler>(immutableSampler));
        }
        return immutableSampler;
    }
    return static_cast<const DawnSampler*>(fSharedContext->globalCache()->getDynamicSampler(desc));
}

bool DawnCommandBuffer::onAddRenderPass(const RenderPassDesc& renderPassDesc,
                                        const Texture* colorTexture,
                                        const Texture* resolveTexture,
                                        const Texture* depthStencilTexture,
                                        SkIPoint resolveOffset,
                                        SkIRect viewport,
                                        const DrawPassList& drawPasses) {
    if (!SkIRect::Intersects(viewport, fRenderTargetBounds)) SK_UNLIKELY {
        return true;
    }
    UniformManager intrinsicValues{Layout::kStd140};
    CollectIntrinsicUniforms(fSharedContext->caps(), viewport, fDstReadBounds, &intrinsicValues);
    const auto uniformData = UniformDataBlock::Wrap(&intrinsicValues);
    const bool usePushConstant = fSharedContext->dawnCaps()
                                         ->resourceBindingRequirements()
                                         .fUsePushConstantsForIntrinsicConstants;

    if (!usePushConstant && !this->updateIntrinsicUniformsAsUBO(uniformData)) SK_UNLIKELY {
        return false;
    }
    if (!this->beginRenderPass(
                renderPassDesc, resolveOffset, colorTexture, resolveTexture, depthStencilTexture))
        SK_UNLIKELY {
        return false;
    }
    if (usePushConstant && !this->updateIntrinsicUniformsAsPushConstant(uniformData)) SK_UNLIKELY {
        return false;
    }
    this->setViewport(viewport);
    for (const auto& drawPass : drawPasses) {
        if (!this->addDrawPass(drawPass.get())) SK_UNLIKELY {
            this->endRenderPass();
            return false;
        }
    }
    return this->endRenderPass();
}

bool DawnCommandBuffer::onAddComputePass(DispatchGroupSpan groups) {
    this->beginComputePass();
    for (const auto& group : groups) {
        group->addResourceRefs(this);
        for (const auto& dispatch : group->dispatches()) {
            this->bindComputePipeline(group->getPipeline(dispatch.fPipelineIndex));
            this->bindDispatchResources(*group, dispatch);
            if (const WorkgroupSize* globalSize =
                        std::get_if<WorkgroupSize>(&dispatch.fGlobalSizeOrIndirect)) {
                this->dispatchWorkgroups(*globalSize);
            } else {
                const BindBufferInfo& indirect =
                        *std::get_if<BindBufferInfo>(&dispatch.fGlobalSizeOrIndirect);
                this->dispatchWorkgroupsIndirect(indirect.fBuffer, indirect.fOffset);
            }
        }
    }
    this->endComputePass();
    return true;
}

bool DawnCommandBuffer::beginRenderPass(const RenderPassDesc& renderPassDesc,
                                        const SkIPoint& resolveOffset,
                                        const Texture* colorTexture,
                                        const Texture* resolveTexture,
                                        const Texture* depthStencilTexture) {
    SkASSERT(!fActiveRenderPassEncoder && !fActiveComputePassEncoder);

    const auto& colorInfo = renderPassDesc.fColorAttachment;
    const auto& resolveInfo = renderPassDesc.fColorResolveAttachment;
    const auto& dsInfo = renderPassDesc.fDepthStencilAttachment;
    const DawnCaps* caps = fSharedContext->dawnCaps();
    auto resolveLoadOpOpt = caps->resolveTextureLoadOp();

    DawnRenderPassInput rsIn{};
    rsIn.has_color_texture = colorTexture != nullptr ? 1 : 0;
    rsIn.has_resolve_texture = resolveTexture != nullptr ? 1 : 0;
    rsIn.has_depth_stencil_texture = depthStencilTexture != nullptr ? 1 : 0;
    rsIn.color_load_op = static_cast<uint8_t>(colorInfo.fLoadOp);
    rsIn.color_store_op = static_cast<uint8_t>(colorInfo.fStoreOp);
    rsIn.color_sample_count =
            colorTexture ? static_cast<uint8_t>(colorTexture->sampleCount()) : 1;
    rsIn.color_width = colorTexture ? colorTexture->dimensions().width() : 0;
    rsIn.color_height = colorTexture ? colorTexture->dimensions().height() : 0;
    rsIn.resolve_load_op = static_cast<uint8_t>(resolveInfo.fLoadOp);
    rsIn.resolve_width = resolveTexture ? resolveTexture->dimensions().width() : 0;
    rsIn.resolve_height = resolveTexture ? resolveTexture->dimensions().height() : 0;
    rsIn.resolve_offset_x = resolveOffset.x();
    rsIn.resolve_offset_y = resolveOffset.y();
    rsIn.ds_format = static_cast<uint8_t>(dsInfo.fFormat);
    rsIn.ds_load_op = static_cast<uint8_t>(dsInfo.fLoadOp);
    rsIn.ds_store_op = static_cast<uint8_t>(dsInfo.fStoreOp);
    rsIn.render_pass_sample_count = static_cast<uint8_t>(renderPassDesc.fSampleCount);
    rsIn.render_area_bounds = to_rs_irect(fRenderAreaBounds);
    rsIn.discard_load_op = static_cast<uint32_t>(caps->discardLoadOp());
    rsIn.discard_store_op = static_cast<uint32_t>(caps->discardStoreOp());
    rsIn.emulate_load_store_resolve = caps->emulateLoadStoreResolve() ? 1 : 0;
    rsIn.has_resolve_texture_load_op = resolveLoadOpOpt.has_value() ? 1 : 0;
    rsIn.resolve_texture_load_op =
            resolveLoadOpOpt.has_value() ? static_cast<uint32_t>(*resolveLoadOpOpt) : 0;
    rsIn.supports_partial_load_resolve = caps->supportsPartialLoadResolve() ? 1 : 0;
    rsIn.supports_render_pass_render_area = caps->supportsRenderPassRenderArea() ? 1 : 0;
    rsIn.supports_cb_timestamps = caps->supportsCommandBufferTimestamps() ? 1 : 0;
    rsIn.has_timestamp_query_buffer = fTimestampQueryBuffer != nullptr ? 1 : 0;
    rsIn.wrote_first_pass_timestamps = fWroteFirstPassTimestamps ? 1 : 0;

    uint8_t wroteFirst = fWroteFirstPassTimestamps ? 1 : 0;
    uint8_t usedEmulate = 0;
    DawnEmulateLoadMsaaPlan emuPlan{};

    const auto* dawnColor = static_cast<const DawnTexture*>(colorTexture);
    const auto* dawnResolve = static_cast<const DawnTexture*>(resolveTexture);
    const auto* dawnDS = static_cast<const DawnTexture*>(depthStencilTexture);

    void* rawEnc = skia_rs_graphite_dawn_begin_render_pass(
            fCommandEncoder.Get(),
            &rsIn,
            renderPassDesc.fClearColor.data(),
            renderPassDesc.fClearDepth,
            renderPassDesc.fClearStencil,
            dawnColor ? dawnColor->renderTextureView().Get() : nullptr,
            dawnResolve ? dawnResolve->renderTextureView().Get() : nullptr,
            dawnDS ? dawnDS->renderTextureView().Get() : nullptr,
            fTimestampQuerySet ? fTimestampQuerySet.Get() : nullptr,
            &wroteFirst,
            &usedEmulate,
            &emuPlan);
    fWroteFirstPassTimestamps = wroteFirst != 0;
    auto enc = wgpu::RenderPassEncoder::Acquire(static_cast<WGPURenderPassEncoder>(rawEnc));

    if (usedEmulate) {
        SkIRect msaaArea = from_rs_irect(emuPlan.msaa_area);
        SkIRect resolveArea = from_rs_irect(emuPlan.resolve_area);
        if (emuPlan.load_resolve) {
            RenderPassDesc rpNoResolve = renderPassDesc;
            rpNoResolve.fColorResolveAttachment = {};
            if (!this->doBlitWithDraw(enc,
                                      rpNoResolve,
                                      dawnResolve->renderTextureView(),
                                      SampleCount::k1,
                                      resolveArea.topLeft(),
                                      msaaArea)) {
                enc.End();
                return false;
            }
        }
        fResolveStepEmulationInfo = {dawnColor, dawnResolve, msaaArea.topLeft(), resolveArea};
    }

    fActiveRenderPassEncoder = std::move(enc);
    return true;
}

bool DawnCommandBuffer::doBlitWithDraw(const wgpu::RenderPassEncoder& renderEncoder,
                                       const RenderPassDesc& frontendRenderPassDescKey,
                                       const wgpu::TextureView& srcTextureView,
                                       SampleCount srcSampleCount,
                                       const SkIPoint& srcOffset,
                                       const SkIRect& dstBounds) {
    DawnResourceProvider::BlitWithDrawEncoder blit =
            fResourceProvider->findOrCreateBlitWithDrawEncoder(frontendRenderPassDescKey,
                                                               srcSampleCount);
    if (!blit) {
        SKIA_LOG_E("Unable to create pipeline to blit with draw");
        return false;
    }
    SkASSERT(renderEncoder);
    blit.EncodeBlit(fSharedContext->device(), renderEncoder, srcTextureView, srcOffset, dstBounds);
    return true;
}

bool DawnCommandBuffer::endRenderPass() {
    SkASSERT(fActiveRenderPassEncoder);
    fActiveRenderPassEncoder.End();
    fActiveRenderPassEncoder = nullptr;
    fBoundStorageFallbackTexture = nullptr;

    if (!fResolveStepEmulationInfo.has_value()) {
        return true;
    }

    RenderPassDesc intermediateRP = {};
    intermediateRP.fColorAttachment = {
            TextureInfoPriv::ViewFormat(fResolveStepEmulationInfo->fResolveTexture->textureInfo()),
            LoadOp::kLoad,
            StoreOp::kStore,
            SampleCount::k1};

    void* rawEnc = skia_rs_graphite_dawn_begin_intermediate_resolve_pass(
            fCommandEncoder.Get(),
            fResolveStepEmulationInfo->fResolveTexture->renderTextureView().Get());
    auto enc = wgpu::RenderPassEncoder::Acquire(static_cast<WGPURenderPassEncoder>(rawEnc));
    bool ok = this->doBlitWithDraw(enc,
                                   intermediateRP,
                                   fResolveStepEmulationInfo->fMSAATexture->renderTextureView(),
                                   fResolveStepEmulationInfo->fMSAATexture->textureInfo().sampleCount(),
                                   fResolveStepEmulationInfo->fMSAAAOffset,
                                   fResolveStepEmulationInfo->fResolveArea);
    enc.End();
    fResolveStepEmulationInfo.reset();
    return ok;
}

bool DawnCommandBuffer::addDrawPass(DrawPass* drawPass) {
    if (!drawPass->addResourceRefs(fResourceProvider, this)) SK_UNLIKELY {
        return false;
    }
    if (fSharedContext->caps()->storageBufferSupport()) {
        this->bindUniformBuffer(drawPass->storageBufferInfo(), UniformSlot::kStorage);
    } else {
        const TextureProxy* proxy = drawPass->storageFallbackTexture();
        fBoundStorageFallbackTexture = proxy ? proxy->texture() : nullptr;
        fBoundUniformBuffersDirty = true;
    }

    for (auto [type, cmdPtr] : drawPass->commands()) {
        switch (type) {
            case DrawPassCommands::Type::kBindGraphicsPipeline: {
                auto bgp = static_cast<DrawPassCommands::BindGraphicsPipeline*>(cmdPtr);
                if (!this->bindGraphicsPipeline(drawPass->getPipeline(bgp->fPipelineIndex))) {
                    return false;
                }
                break;
            }
            case DrawPassCommands::Type::kSetBlendConstants:
                this->setBlendConstants(
                        static_cast<DrawPassCommands::SetBlendConstants*>(cmdPtr)->fBlendConstants);
                break;
            case DrawPassCommands::Type::kBindUniformBuffer: {
                auto bub = static_cast<DrawPassCommands::BindUniformBuffer*>(cmdPtr);
                this->bindUniformBuffer(bub->fInfo, bub->fSlot);
                break;
            }
            case DrawPassCommands::Type::kBindStaticDataBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindStaticDataBuffer*>(cmdPtr);
                this->bindInputBuffer(bdb->fStaticData.fBuffer,
                                      bdb->fStaticData.fOffset,
                                      DawnGraphicsPipeline::kStaticDataBufferIndex);
                break;
            }
            case DrawPassCommands::Type::kBindAppendDataBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindAppendDataBuffer*>(cmdPtr);
                this->bindInputBuffer(bdb->fAppendData.fBuffer,
                                      bdb->fAppendData.fOffset,
                                      DawnGraphicsPipeline::kAppendDataBufferIndex);
                break;
            }
            case DrawPassCommands::Type::kBindIndexBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindIndexBuffer*>(cmdPtr);
                this->bindIndexBuffer(bdb->fIndices.fBuffer, bdb->fIndices.fOffset);
                break;
            }
            case DrawPassCommands::Type::kBindIndirectBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindIndirectBuffer*>(cmdPtr);
                this->bindIndirectBuffer(bdb->fIndirect.fBuffer, bdb->fIndirect.fOffset);
                break;
            }
            case DrawPassCommands::Type::kBindTexturesAndSamplers:
                this->bindTextureAndSamplers(
                        *drawPass, *static_cast<DrawPassCommands::BindTexturesAndSamplers*>(cmdPtr));
                break;
            case DrawPassCommands::Type::kSetScissor:
                this->setScissor(static_cast<DrawPassCommands::SetScissor*>(cmdPtr)->fScissor);
                break;
            case DrawPassCommands::Type::kDraw: {
                auto d = static_cast<DrawPassCommands::Draw*>(cmdPtr);
                this->draw(d->fType, d->fBaseVertex, d->fVertexCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexed: {
                auto d = static_cast<DrawPassCommands::DrawIndexed*>(cmdPtr);
                this->drawIndexed(d->fType, d->fBaseIndex, d->fIndexCount, d->fBaseVertex);
                break;
            }
            case DrawPassCommands::Type::kDrawInstanced: {
                auto d = static_cast<DrawPassCommands::DrawInstanced*>(cmdPtr);
                this->drawInstanced(
                        d->fType, d->fBaseVertex, d->fVertexCount, d->fBaseInstance, d->fInstanceCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexedInstanced: {
                auto d = static_cast<DrawPassCommands::DrawIndexedInstanced*>(cmdPtr);
                this->drawIndexedInstanced(d->fType,
                                           d->fBaseIndex,
                                           d->fIndexCount,
                                           d->fBaseVertex,
                                           d->fBaseInstance,
                                           d->fInstanceCount);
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
                SKIA_LOG_E("DawnCommandBuffer does not support the addition of barriers.");
                break;
        }
    }
    return true;
}

bool DawnCommandBuffer::bindGraphicsPipeline(const GraphicsPipeline* graphicsPipeline) {
    SkASSERT(fActiveRenderPassEncoder);
    auto* dawnPipe = static_cast<const DawnGraphicsPipeline*>(graphicsPipeline);
    auto& wgpuPipe = dawnPipe->dawnRenderPipeline();
    if (!wgpuPipe) SK_UNLIKELY {
        return false;
    }
    fActiveGraphicsPipeline = dawnPipe;
    fActiveRenderPassEncoder.SetPipeline(wgpuPipe);
    fBoundUniformBuffersDirty = true;

    if (skia_rs_graphite_dawn_bind_pipeline_needs_dst_copy(
                static_cast<uint8_t>(fActiveGraphicsPipeline->dstReadStrategy()),
                fActiveGraphicsPipeline->numFragTexturesAndSamplers())) {
        wgpu::BindGroup bg = fResourceProvider->findOrCreateSingleTextureSamplerBindGroup(
                static_cast<const DawnSampler*>(fDstCopy.second),
                static_cast<const DawnTexture*>(fDstCopy.first));
        fActiveRenderPassEncoder.SetBindGroup(DawnGraphicsPipeline::kTextureBindGroupIndex, bg);
    }
    return true;
}

void DawnCommandBuffer::bindUniformBuffer(const BindBufferInfo& info, UniformSlot slot) {
    SkASSERT(fActiveRenderPassEncoder);
    unsigned int idx = (slot == UniformSlot::kStorage)
            ? DawnGraphicsPipeline::kStorageBufferIndex
            : DawnGraphicsPipeline::kCombinedUniformIndex;
    SkASSERT(slot == UniformSlot::kCombinedUniforms || slot == UniformSlot::kStorage);
    fBoundUniforms[idx] = info;
    fBoundUniformBuffersDirty = true;
}

void DawnCommandBuffer::bindInputBuffer(const Buffer* buffer,
                                        size_t offset,
                                        uint32_t bindingIndex) {
    SkASSERT(fActiveRenderPassEncoder);
    if (buffer) {
        fActiveRenderPassEncoder.SetVertexBuffer(
                bindingIndex, static_cast<const DawnBuffer*>(buffer)->dawnBuffer(), offset);
    }
}

void DawnCommandBuffer::bindIndexBuffer(const Buffer* indexBuffer, size_t offset) {
    SkASSERT(fActiveRenderPassEncoder);
    if (indexBuffer) {
        fActiveRenderPassEncoder.SetIndexBuffer(
                static_cast<const DawnBuffer*>(indexBuffer)->dawnBuffer(),
                wgpu::IndexFormat::Uint16,
                offset);
    }
}

void DawnCommandBuffer::bindIndirectBuffer(const Buffer* indirectBuffer, size_t offset) {
    if (indirectBuffer) {
        fCurrentIndirectBuffer = static_cast<const DawnBuffer*>(indirectBuffer)->dawnBuffer();
        fCurrentIndirectBufferOffset = offset;
    } else {
        fCurrentIndirectBuffer = nullptr;
        fCurrentIndirectBufferOffset = 0;
    }
}

void DawnCommandBuffer::bindTextureAndSamplers(
        const DrawPass&, const DrawPassCommands::BindTexturesAndSamplers& command) {
    SkASSERT(fActiveRenderPassEncoder && fActiveGraphicsPipeline);
    const int n = command.fNumTexSamplers;
    const bool hasDst = fActiveGraphicsPipeline->dstReadStrategy() == DstReadStrategy::kTextureCopy;

    if (n == 1 && !hasDst) {
        const auto* tex = static_cast<const DawnTexture*>(command.fTextures[0]->texture());
#if !defined(__EMSCRIPTEN__)
        const bool isStatic0 = DawnDescriptorIsValid(tex->dawnTextureInfo().fYcbcrVkDescriptor);
#else
        const bool isStatic0 = false;
#endif
        if (!isStatic0) {
            const auto* sampler = this->getSampler(command, 0);
            wgpu::BindGroup bg =
                    fResourceProvider->findOrCreateSingleTextureSamplerBindGroup(sampler, tex);
            fActiveRenderPassEncoder.SetBindGroup(DawnGraphicsPipeline::kTextureBindGroupIndex, bg);
            return;
        }
    }

    skia_private::STArray<8, uint8_t> isStatic;
    skia_private::STArray<8, void*> samplers;
    skia_private::STArray<8, void*> views;
    isStatic.resize(n);
    samplers.resize(n);
    views.resize(n);
    for (int i = 0; i < n; ++i) {
        const auto* t =
                static_cast<const DawnTexture*>(SK_UNSAFE_TODO(command.fTextures[i]->texture()));
#if !defined(__EMSCRIPTEN__)
        isStatic[i] = DawnDescriptorIsValid(t->dawnTextureInfo().fYcbcrVkDescriptor) ? 1 : 0;
#else
        isStatic[i] = 0;
#endif
        const auto* s = this->getSampler(command, i);
        samplers[i] = s ? s->dawnSampler().Get() : nullptr;
        views[i] = t->sampleTextureView().Get();
    }

    const auto& groupLayouts = fActiveGraphicsPipeline->dawnGroupLayouts();
    skia_rs_graphite_dawn_bind_textures_and_samplers(
            fSharedContext->device().Get(),
            fActiveRenderPassEncoder.Get(),
            groupLayouts[DawnGraphicsPipeline::kTextureBindGroupIndex].Get(),
            n,
            static_cast<uint8_t>(fActiveGraphicsPipeline->dstReadStrategy()),
            isStatic.data(),
            samplers.data(),
            views.data(),
            hasDst ? static_cast<const DawnSampler*>(fDstCopy.second)->dawnSampler().Get()
                   : nullptr,
            hasDst ? static_cast<const DawnTexture*>(fDstCopy.first)->sampleTextureView().Get()
                   : nullptr);
}

void DawnCommandBuffer::syncUniformBuffers() {
    if (!fBoundUniformBuffersDirty) {
        return;
    }
    fBoundUniformBuffersDirty = false;

    const bool usePushConstants = fSharedContext->dawnCaps()
                                          ->resourceBindingRequirements()
                                          .fUsePushConstantsForIntrinsicConstants;
    const bool useStorageBuffers = fSharedContext->caps()->storageBufferSupport();
    const bool usesStorage = fActiveGraphicsPipeline->usesStorageBuffer();
    const bool hasCombined = fActiveGraphicsPipeline->hasCombinedUniforms();

    wgpu::BindGroup cachedSingleBg;
    if (usePushConstants && !usesStorage && hasCombined) {
        cachedSingleBg = fResourceProvider->findOrCreateSingleUniformBindGroup(
                fBoundUniforms[DawnGraphicsPipeline::kCombinedUniformIndex]);
    }

    void* boundBufs[3]{};
    uint32_t boundOffsets[3]{};
    uint32_t boundSizes[3]{};
    for (size_t i = 0; i < 3; ++i) {
        if (fBoundUniforms[i]) {
            boundBufs[i] = static_cast<const DawnBuffer*>(fBoundUniforms[i].fBuffer)
                                   ->dawnBuffer()
                                   .Get();
            boundOffsets[i] = fBoundUniforms[i].fOffset;
            boundSizes[i] = fBoundUniforms[i].fSize;
        }
    }

    void* nullBuf = cachedSingleBg ? nullptr : fResourceProvider->getOrCreateNullBuffer().Get();
    void* fallbackView =
            fBoundStorageFallbackTexture
                    ? static_cast<const DawnTexture*>(fBoundStorageFallbackTexture)
                              ->sampleTextureView()
                              .Get()
                    : nullptr;
    void* nullTexView = (!cachedSingleBg && !useStorageBuffers && !fallbackView)
                                ? fResourceProvider->getOrCreateNullTextureView().Get()
                                : nullptr;

    const auto& groupLayouts = fActiveGraphicsPipeline->dawnGroupLayouts();
    skia_rs_graphite_dawn_sync_uniform_buffers(
            fSharedContext->device().Get(),
            fActiveRenderPassEncoder.Get(),
            groupLayouts[DawnGraphicsPipeline::kUniformBufferBindGroupIndex].Get(),
            usePushConstants ? 1 : 0,
            useStorageBuffers ? 1 : 0,
            usesStorage ? 1 : 0,
            hasCombined ? 1 : 0,
            boundBufs,
            boundOffsets,
            boundSizes,
            nullBuf,
            fallbackView,
            nullTexView,
            cachedSingleBg ? cachedSingleBg.Get() : nullptr);
}

void DawnCommandBuffer::setScissor(const Scissor& scissor) {
    SkASSERT(fActiveRenderPassEncoder);
    SkIRect rect = scissor.getRect(fReplayTranslation, fRenderAreaBounds);
    fActiveRenderPassEncoder.SetScissorRect(rect.x(), rect.y(), rect.width(), rect.height());
}

bool DawnCommandBuffer::updateIntrinsicUniformsAsUBO(UniformDataBlock uniformData) {
    BindBufferInfo binding =
            fResourceProvider->findOrCreateIntrinsicBindBufferInfo(this, uniformData);
    if (!binding) {
        return false;
    }
    if (binding == fBoundUniforms[DawnGraphicsPipeline::kIntrinsicUniformBufferIndex]) {
        return true;
    }
    fBoundUniforms[DawnGraphicsPipeline::kIntrinsicUniformBufferIndex] = binding;
    fBoundUniformBuffersDirty = true;
    return true;
}

bool DawnCommandBuffer::updateIntrinsicUniformsAsPushConstant(UniformDataBlock uniformData) {
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(uniformData.size() <= DawnGraphicsPipeline::kIntrinsicUniformSize);
    fActiveRenderPassEncoder.SetImmediates(0, uniformData.data(), uniformData.size());
    return true;
}

void DawnCommandBuffer::setViewport(SkIRect viewport) {
    SkASSERT(fActiveRenderPassEncoder);
    fActiveRenderPassEncoder.SetViewport(
            viewport.x(), viewport.y(), viewport.width(), viewport.height(), 0, 1);
}

void DawnCommandBuffer::setBlendConstants(std::array<float, 4> blendConstants) {
    SkASSERT(fActiveRenderPassEncoder);
    wgpu::Color c = {blendConstants[0], blendConstants[1], blendConstants[2], blendConstants[3]};
    fActiveRenderPassEncoder.SetBlendConstant(&c);
}

void DawnCommandBuffer::draw(PrimitiveType type,
                             unsigned int baseVertex,
                             unsigned int vertexCount) {
    SkASSERT(fActiveRenderPassEncoder && fActiveGraphicsPipeline->primitiveType() == type);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.Draw(vertexCount, 1, baseVertex);
}

void DawnCommandBuffer::drawIndexed(PrimitiveType type,
                                    unsigned int baseIndex,
                                    unsigned int indexCount,
                                    unsigned int baseVertex) {
    SkASSERT(fActiveRenderPassEncoder && fActiveGraphicsPipeline->primitiveType() == type);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.DrawIndexed(indexCount, 1, baseIndex, baseVertex);
}

void DawnCommandBuffer::drawInstanced(PrimitiveType type,
                                      unsigned int baseVertex,
                                      unsigned int vertexCount,
                                      unsigned int baseInstance,
                                      unsigned int instanceCount) {
    SkASSERT(fActiveRenderPassEncoder && fActiveGraphicsPipeline->primitiveType() == type);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.Draw(vertexCount, instanceCount, baseVertex, baseInstance);
}

void DawnCommandBuffer::drawIndexedInstanced(PrimitiveType type,
                                             unsigned int baseIndex,
                                             unsigned int indexCount,
                                             unsigned int baseVertex,
                                             unsigned int baseInstance,
                                             unsigned int instanceCount) {
    SkASSERT(fActiveRenderPassEncoder && fActiveGraphicsPipeline->primitiveType() == type);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.DrawIndexed(
            indexCount, instanceCount, baseIndex, baseVertex, baseInstance);
}

void DawnCommandBuffer::drawIndirect(PrimitiveType type) {
    SkASSERT(fActiveRenderPassEncoder && fActiveGraphicsPipeline->primitiveType() == type &&
             fCurrentIndirectBuffer);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.DrawIndirect(fCurrentIndirectBuffer, fCurrentIndirectBufferOffset);
}

void DawnCommandBuffer::drawIndexedIndirect(PrimitiveType type) {
    SkASSERT(fActiveRenderPassEncoder && fActiveGraphicsPipeline->primitiveType() == type &&
             fCurrentIndirectBuffer);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.DrawIndexedIndirect(fCurrentIndirectBuffer,
                                                 fCurrentIndirectBufferOffset);
}

void DawnCommandBuffer::beginComputePass() {
    SkASSERT(!fActiveRenderPassEncoder && !fActiveComputePassEncoder);
    uint8_t wroteFirst = fWroteFirstPassTimestamps ? 1 : 0;
    void* raw = skia_rs_graphite_dawn_begin_compute_pass(
            fCommandEncoder.Get(),
            fTimestampQuerySet ? fTimestampQuerySet.Get() : nullptr,
            fSharedContext->dawnCaps()->supportsCommandBufferTimestamps() ? 1 : 0,
            fTimestampQueryBuffer != nullptr ? 1 : 0,
            &wroteFirst);
    fWroteFirstPassTimestamps = wroteFirst != 0;
    fActiveComputePassEncoder =
            wgpu::ComputePassEncoder::Acquire(static_cast<WGPUComputePassEncoder>(raw));
}

void DawnCommandBuffer::bindComputePipeline(const ComputePipeline* computePipeline) {
    SkASSERT(fActiveComputePassEncoder);
    fActiveComputePipeline = static_cast<const DawnComputePipeline*>(computePipeline);
    fActiveComputePassEncoder.SetPipeline(fActiveComputePipeline->dawnComputePipeline());
}

void DawnCommandBuffer::bindDispatchResources(const DispatchGroup& group,
                                              const DispatchGroup::Dispatch& dispatch) {
    SkASSERT(fActiveComputePassEncoder && fActiveComputePipeline);
    skia_private::STArray<16, SkiaRsDawnComputeBinding> bindings;
    bindings.reserve(static_cast<int>(dispatch.fBindings.size()));
    for (const ResourceBinding& b : dispatch.fBindings) {
        if (const BindBufferInfo* buf = std::get_if<BindBufferInfo>(&b.fResource)) {
            bindings.push_back({static_cast<uint32_t>(b.fIndex),
                                0,
                                static_cast<const DawnBuffer*>(buf->fBuffer)->dawnBuffer().Get(),
                                buf->fOffset,
                                buf->fSize});
        } else if (const TextureIndex* ti = std::get_if<TextureIndex>(&b.fResource)) {
            const auto* tex = static_cast<const DawnTexture*>(group.getTexture(ti->fValue));
            SkASSERT(tex);
            bindings.push_back(
                    {static_cast<uint32_t>(b.fIndex), 1, tex->sampleTextureView().Get(), 0, 0});
        } else if (const SamplerIndex* si = std::get_if<SamplerIndex>(&b.fResource)) {
            const auto* s = static_cast<const DawnSampler*>(group.getSampler(si->fValue));
            bindings.push_back({static_cast<uint32_t>(b.fIndex), 2, s->dawnSampler().Get(), 0, 0});
        } else {
            SK_ABORT("unsupported dispatch resource type");
        }
    }
    skia_rs_graphite_dawn_bind_compute_dispatch(fSharedContext->device().Get(),
                                                fActiveComputePassEncoder.Get(),
                                                fActiveComputePipeline->dawnGroupLayout().Get(),
                                                bindings.data(),
                                                bindings.size());
}

void DawnCommandBuffer::dispatchWorkgroups(const WorkgroupSize& globalSize) {
    SkASSERT(fActiveComputePassEncoder && fActiveComputePipeline);
    fActiveComputePassEncoder.DispatchWorkgroups(
            globalSize.fWidth, globalSize.fHeight, globalSize.fDepth);
}

void DawnCommandBuffer::dispatchWorkgroupsIndirect(const Buffer* indirectBuffer,
                                                   size_t indirectBufferOffset) {
    SkASSERT(fActiveComputePassEncoder && fActiveComputePipeline);
    fActiveComputePassEncoder.DispatchWorkgroupsIndirect(
            static_cast<const DawnBuffer*>(indirectBuffer)->dawnBuffer(), indirectBufferOffset);
}

void DawnCommandBuffer::endComputePass() {
    SkASSERT(fActiveComputePassEncoder);
    fActiveComputePassEncoder.End();
    fActiveComputePassEncoder = nullptr;
}

bool DawnCommandBuffer::onCopyBufferToBuffer(const Buffer* srcBuffer,
                                             size_t srcOffset,
                                             const Buffer* dstBuffer,
                                             size_t dstOffset,
                                             size_t size) {
    SkASSERT(!fActiveRenderPassEncoder && !fActiveComputePassEncoder);
    fCommandEncoder.CopyBufferToBuffer(static_cast<const DawnBuffer*>(srcBuffer)->dawnBuffer(),
                                       srcOffset,
                                       static_cast<const DawnBuffer*>(dstBuffer)->dawnBuffer(),
                                       dstOffset,
                                       size);
    return true;
}

bool DawnCommandBuffer::onCopyTextureToBuffer(const Texture* texture,
                                              SkIRect srcRect,
                                              const Buffer* buffer,
                                              size_t bufferOffset,
                                              size_t bufferRowBytes) {
    SkASSERT(!fActiveRenderPassEncoder && !fActiveComputePassEncoder);
    const auto* wgpuTex = static_cast<const DawnTexture*>(texture);
    skia_rs_graphite_dawn_copy_texture_to_buffer(
            fCommandEncoder.Get(),
            wgpuTex->dawnTexture().Get(),
            static_cast<uint32_t>(wgpuTex->dawnTextureInfo().fAspect),
            static_cast<uint32_t>(srcRect.x()),
            static_cast<uint32_t>(srcRect.y()),
            static_cast<uint32_t>(srcRect.width()),
            static_cast<uint32_t>(srcRect.height()),
            static_cast<const DawnBuffer*>(buffer)->dawnBuffer().Get(),
            bufferOffset,
            static_cast<uint32_t>(bufferRowBytes));
    return true;
}

bool DawnCommandBuffer::onCopyBufferToTexture(const Buffer* buffer,
                                              const Texture* texture,
                                              const BufferTextureCopyData* copyData,
                                              int count) {
    SkASSERT(!fActiveRenderPassEncoder && !fActiveComputePassEncoder);
    skia_private::STArray<8, SkiaRsDawnBufToTexCopy> copies;
    copies.reserve(count);
    for (int i = 0; i < count; ++i) {
        const auto& c = SK_UNSAFE_TODO(copyData[i]);
        copies.push_back({c.fBufferOffset,
                          static_cast<uint32_t>(c.fBufferRowBytes),
                          static_cast<uint32_t>(c.fMipLevel),
                          static_cast<uint32_t>(c.fRect.x()),
                          static_cast<uint32_t>(c.fRect.y()),
                          static_cast<uint32_t>(c.fRect.width()),
                          static_cast<uint32_t>(c.fRect.height())});
    }
    skia_rs_graphite_dawn_copy_buffer_to_texture(
            fCommandEncoder.Get(),
            static_cast<const DawnBuffer*>(buffer)->dawnBuffer().Get(),
            static_cast<const DawnTexture*>(texture)->dawnTexture().Get(),
            copies.data(),
            copies.size());
    return true;
}

bool DawnCommandBuffer::onCopyTextureToTexture(const Texture* src,
                                               SkIRect srcRect,
                                               const Texture* dst,
                                               SkIPoint dstPoint,
                                               int mipLevel) {
    SkASSERT(!fActiveRenderPassEncoder && !fActiveComputePassEncoder);
    skia_rs_graphite_dawn_copy_texture_to_texture(
            fCommandEncoder.Get(),
            static_cast<const DawnTexture*>(src)->dawnTexture().Get(),
            static_cast<uint32_t>(srcRect.fLeft),
            static_cast<uint32_t>(srcRect.fTop),
            static_cast<const DawnTexture*>(dst)->dawnTexture().Get(),
            static_cast<uint32_t>(dstPoint.fX),
            static_cast<uint32_t>(dstPoint.fY),
            static_cast<uint32_t>(mipLevel),
            static_cast<uint32_t>(srcRect.width()),
            static_cast<uint32_t>(srcRect.height()));
    return true;
}

bool DawnCommandBuffer::onSynchronizeBufferToCpu(const Buffer*, bool*) { return true; }

bool DawnCommandBuffer::onClearBuffer(const Buffer* buffer, size_t offset, size_t size) {
    SkASSERT(!fActiveRenderPassEncoder && !fActiveComputePassEncoder);
    fCommandEncoder.ClearBuffer(static_cast<const DawnBuffer*>(buffer)->dawnBuffer(), offset, size);
    return true;
}

}  // namespace skgpu::graphite
