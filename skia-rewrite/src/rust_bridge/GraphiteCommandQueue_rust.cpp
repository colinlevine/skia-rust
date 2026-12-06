/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-tasks` (RenderPassDesc, CommandBuffer, GpuWorkSubmission, QueueManager).

#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/GpuWorkSubmission.h"
#include "src/gpu/graphite/QueueManager.h"
#include "src/gpu/graphite/RenderPassDesc.h"

#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkTileMode.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/Recording.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/RecordingPriv.h"
#include "src/gpu/graphite/Resource.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/Sampler.h"  // IWYU pragma: keep
#include "src/gpu/graphite/Surface_Graphite.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/buffer/Buffer.h"
#include "src/gpu/graphite/buffer/UploadBufferManager.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"
#include "src/gpu/graphite/draw/DrawPass.h"
#include "src/gpu/graphite/task/Task.h"
#include "src/gpu/graphite/task/TaskList.h"
#include "src/rust_bridge/gen/skia_rs_graphite_tasks.h"

#if defined(SK_DEBUG)
#include "src/gpu/graphite/SharedContext.h"
#endif

#include <algorithm>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace {

static_assert(sizeof(FfiIRect) == sizeof(SkIRect) && sizeof(FfiIPoint) == sizeof(SkIPoint) &&
              sizeof(FfiISize) == sizeof(SkISize) &&
              sizeof(FfiAttachmentDesc) == sizeof(skgpu::graphite::AttachmentDesc));
static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kLoad) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::LoadOp::kDiscard) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::StoreOp::kStore) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::StoreOp::kDiscard) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kUnsupported) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kNoneRequired) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kReadFromInput) == 3);

inline FfiIRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkIRect from_rs(const FfiIRect& r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
inline FfiIPoint to_rs(const SkIPoint& p) { return {p.fX, p.fY}; }
inline FfiISize to_rs(const SkISize& s) { return {s.fWidth, s.fHeight}; }

inline FfiAttachmentDesc to_rs(const skgpu::graphite::AttachmentDesc& a) {
    return {static_cast<uint8_t>(a.fFormat), static_cast<uint8_t>(a.fLoadOp),
            static_cast<uint8_t>(a.fStoreOp), static_cast<uint8_t>(a.fSampleCount)};
}
inline skgpu::graphite::AttachmentDesc from_rs(const FfiAttachmentDesc& a) {
    return {static_cast<skgpu::graphite::TextureFormat>(a.format), static_cast<skgpu::graphite::LoadOp>(a.load_op),
            static_cast<skgpu::graphite::StoreOp>(a.store_op), static_cast<skgpu::graphite::SampleCount>(a.sample_count)};
}

inline FfiRenderPassDesc to_rs(const skgpu::graphite::RenderPassDesc& d) {
    return {to_rs(d.fColorAttachment), to_rs(d.fColorResolveAttachment), to_rs(d.fDepthStencilAttachment),
            d.fWriteSwizzle.asKey(), static_cast<uint8_t>(d.fSampleCount), static_cast<uint8_t>(d.fDstReadStrategy),
            {d.fClearColor[0], d.fClearColor[1], d.fClearColor[2], d.fClearColor[3]},
            d.fClearDepth, d.fClearStencil};
}

#ifndef SKIA_RS_U_skgpu_Swizzle_anonymous_swizzle_from_key_uint16__e45f20
#define SKIA_RS_U_skgpu_Swizzle_anonymous_swizzle_from_key_uint16__e45f20
inline skgpu::Swizzle swizzle_from_key(uint16_t key) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto ch = [](uint16_t idx) -> char { return idx < 6 ? kChars[idx] : 'r'; };
    return skgpu::Swizzle(ch(key & 0xf), ch((key >> 4) & 0xf), ch((key >> 8) & 0xf), ch((key >> 12) & 0xf));
}
#endif

inline skgpu::graphite::RenderPassDesc from_rs(const FfiRenderPassDesc& d) {
    skgpu::graphite::RenderPassDesc out;
    out.fColorAttachment = from_rs(d.color_attachment);
    out.fColorResolveAttachment = from_rs(d.color_resolve_attachment);
    out.fDepthStencilAttachment = from_rs(d.depth_stencil_attachment);
    out.fWriteSwizzle = swizzle_from_key(d.write_swizzle_key);
    out.fSampleCount = static_cast<skgpu::graphite::SampleCount>(d.sample_count);
    out.fDstReadStrategy = static_cast<skgpu::graphite::DstReadStrategy>(d.dst_read_strategy);
    std::copy_n(d.clear_color, 4, out.fClearColor.begin());
    out.fClearDepth = d.clear_depth;
    out.fClearStencil = d.clear_stencil;
    return out;
}

template <typename Fn>
SkString rs_to_skstring(Fn&& fn) {
    char stack_buf[256];
    size_t len = fn(reinterpret_cast<uint8_t*>(stack_buf), sizeof(stack_buf));
    if (len <= sizeof(stack_buf)) { return SkString(stack_buf, len); }
    SkString out(len);
    fn(reinterpret_cast<uint8_t*>(out.data()), len);
    return out;
}

uint8_t resolve_ds_format_cb(void* ctx, uint32_t flags) {
    return static_cast<uint8_t>(static_cast<const skgpu::graphite::Caps*>(ctx)->getDepthStencilFormat(
            static_cast<skgpu::graphite::DepthStencilFlags>(flags)));
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// RenderPassDesc
// ============================================================================

RenderPassDesc RenderPassDesc::Make(const Caps* caps, const TextureInfo& targetInfo,
                                    LoadOp loadOp, StoreOp storeOp,
                                    SkEnumBitMask<DepthStencilFlags> depthStencilFlags,
                                    const std::array<float, 4>& clearColor,
                                    bool requiresMSAA, Swizzle writeSwizzle,
                                    const DstReadStrategy dstReadStrategy) {
    SkASSERT(storeOp == StoreOp::kStore);
    uint8_t targetSamples = static_cast<uint8_t>(targetInfo.sampleCount());
    FfiRenderPassMakeParams params{
            static_cast<uint8_t>(TextureInfoPriv::ViewFormat(targetInfo)),
            targetSamples,
            requiresMSAA ? static_cast<uint8_t>(caps->getCompatibleMSAASampleCount(targetInfo)) : targetSamples,
            caps->isRenderableWithMSRTSS(targetInfo),
            caps->avoidDepthMode(),
            static_cast<uint8_t>(loadOp),
            static_cast<uint8_t>(storeOp),
            static_cast<uint8_t>(dstReadStrategy),
            static_cast<uint32_t>(depthStencilFlags.value()),
            {clearColor[0], clearColor[1], clearColor[2], clearColor[3]},
            requiresMSAA,
            writeSwizzle.asKey(),
    };
    return from_rs(skia_rs_graphite_tasks_render_pass_desc_make(
            &params, &resolve_ds_format_cb, const_cast<Caps*>(caps)));
}

SkString RenderPassDesc::toString() const {
    FfiRenderPassDesc rs = to_rs(*this);
    const char *c = TextureFormatName(fColorAttachment.fFormat),
               *r = TextureFormatName(fColorResolveAttachment.fFormat),
               *ds = TextureFormatName(fDepthStencilAttachment.fFormat);
    return rs_to_skstring([&](uint8_t* b, size_t n) {
        return skia_rs_graphite_tasks_render_pass_desc_to_string(&rs, c, r, ds, b, n);
    });
}

SkString RenderPassDesc::toPipelineLabel() const {
    SkASSERT(fColorAttachment.fFormat != TextureFormat::kUnsupported);
    SkASSERT(fColorResolveAttachment.fFormat == TextureFormat::kUnsupported ||
             (fColorResolveAttachment.fFormat == fColorAttachment.fFormat &&
              fColorResolveAttachment.fSampleCount == SampleCount::k1));
    SkASSERT(fColorAttachment.fSampleCount == fSampleCount ||
             (fColorAttachment.fSampleCount == SampleCount::k1 && fSampleCount > SampleCount::k1));

    FfiRenderPassDesc rs = to_rs(*this);
    const char* c = TextureFormatName(fColorAttachment.fFormat);
    const char* ds = (fDepthStencilAttachment.fFormat != TextureFormat::kUnsupported)
            ? TextureFormatName(fDepthStencilAttachment.fFormat) : "{}";
    return rs_to_skstring([&](uint8_t* b, size_t n) {
        return skia_rs_graphite_tasks_render_pass_desc_to_pipeline_label(&rs, c, ds, b, n);
    });
}

SkString AttachmentDesc::toString() const {
    FfiAttachmentDesc rs = to_rs(*this);
    const char* name = (fFormat != TextureFormat::kUnsupported) ? TextureFormatName(fFormat) : "";
    return rs_to_skstring([&](uint8_t* b, size_t n) {
        return skia_rs_graphite_tasks_attachment_to_string(rs, name, b, n);
    });
}

bool AttachmentDesc::isCompatible(const TextureInfo& texInfo) const {
    return skia_rs_graphite_tasks_attachment_is_compatible(
            to_rs(*this), static_cast<uint8_t>(TextureInfoPriv::ViewFormat(texInfo)),
            static_cast<uint8_t>(texInfo.sampleCount()));
}

// ============================================================================
// CommandBuffer
// ============================================================================

CommandBuffer::CommandBuffer(Protected isProtected) : fIsProtected(isProtected) {}
CommandBuffer::~CommandBuffer() { this->releaseResources(); }

void CommandBuffer::releaseResources() {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    fCommandBufferResources.clear();
}

void CommandBuffer::resetCommandBuffer() {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    fDstCopy = {nullptr, nullptr};
    this->releaseResources();
    this->onResetCommandBuffer();
    fBuffersToAsyncMap.clear();
    fNumPendingCommands = 0;
    fNumPendingPasses = 0;
}

void CommandBuffer::trackResource(sk_sp<Resource> resource) {
    fCommandBufferResources.push_back(std::move(resource));
}

#if defined(SK_DEBUG)
bool CommandBuffer::isResourceTracked(const Resource* resource) {
    for (const gr_cb<Resource>& r : fCommandBufferResources) {
        if (r.get() == resource) { return true; }
    }
    return this->resourceProvider()->sharedContext()->globalCache()->isResourceTracked(resource);
}
#endif

void CommandBuffer::addBuffersToAsyncMapOnSubmit(SkSpan<const sk_sp<Buffer>> buffers) {
    for (const auto& b : buffers) { SkASSERT(b); fBuffersToAsyncMap.push_back(b); }
}

SkSpan<const sk_sp<Buffer>> CommandBuffer::buffersToAsyncMapOnSubmit() const { return fBuffersToAsyncMap; }

bool CommandBuffer::addRenderPass(const RenderPassDesc& renderPassDesc,
                                  sk_sp<Texture> colorTexture, sk_sp<Texture> resolveTexture,
                                  sk_sp<Texture> depthStencilTexture, const Texture* dstCopy,
                                  SkIRect dstReadBounds, SkIPoint resolveOffset,
                                  SkISize viewportDims, const DrawPassList& drawPasses) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(!dstCopy || this->isResourceTracked(dstCopy));

    skia_private::STArray<4, FfiIRect> passBounds;
    skia_private::STArray<4, int32_t> passCmdCounts;
    passBounds.reserve_exact(drawPasses.size());
    passCmdCounts.reserve_exact(drawPasses.size());
    for (const auto& dp : drawPasses) {
        passBounds.push_back(to_rs(dp->bounds()));
        passCmdCounts.push_back(dp->commandCount());
    }

    FfiRenderPassPlan plan = skia_rs_graphite_tasks_cb_plan_render_pass(
            passBounds.data(), passCmdCounts.data(), static_cast<size_t>(drawPasses.size()),
            static_cast<uint8_t>(renderPassDesc.fColorAttachment.fLoadOp),
            to_rs(fRenderTargetBounds), to_rs(fReplayTranslation), to_rs(dstReadBounds),
            dstCopy != nullptr, dstCopy ? to_rs(dstCopy->dimensions()) : FfiISize{0, 0},
            to_rs(viewportDims));

    fRenderAreaBounds = from_rs(plan.render_area_bounds);
    if (plan.skip_pass) { return true; }

    fDstCopy.first = dstCopy;
    fDstReadBounds = from_rs(plan.dst_read_bounds);
    if (dstCopy && !fDstCopy.second) {
        sk_sp<Sampler> nn = this->resourceProvider()->findOrCreateCompatibleSampler(
                {SkFilterMode::kNearest, SkTileMode::kClamp});
        fDstCopy.second = nn.get();
        this->trackResource(std::move(nn));
    }

    if (!this->onAddRenderPass(renderPassDesc, colorTexture.get(), resolveTexture.get(),
                               depthStencilTexture.get(), resolveOffset, from_rs(plan.viewport), drawPasses)) {
        return false;
    }
    if (colorTexture) { this->trackResource(std::move(colorTexture)); }
    if (resolveTexture) { this->trackResource(std::move(resolveTexture)); }
    if (depthStencilTexture) { this->trackResource(std::move(depthStencilTexture)); }
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands += plan.total_commands;
    fNumPendingPasses++;
    return true;
}

bool CommandBuffer::addComputePass(DispatchGroupSpan dispatchGroups) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    if (!this->onAddComputePass(dispatchGroups)) { return false; }
    SkDEBUGCODE(fHasWork = true;)
    for (const auto& g : dispatchGroups) { fNumPendingCommands += g->dispatches().size(); }
    fNumPendingPasses++;
    return true;
}

bool CommandBuffer::copyBufferToBuffer(const Buffer* srcBuffer, size_t srcOffset,
                                       sk_sp<Buffer> dstBuffer, size_t dstOffset, size_t size) {
    SkASSERT(srcBuffer && this->isResourceTracked(srcBuffer) && dstBuffer);
    if (!this->onCopyBufferToBuffer(srcBuffer, srcOffset, dstBuffer.get(), dstOffset, size)) { return false; }
    this->trackResource(std::move(dstBuffer));
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::copyTextureToBuffer(sk_sp<Texture> texture, SkIRect srcRect,
                                        sk_sp<Buffer> buffer, size_t bufferOffset, size_t bufferRowBytes) {
    SkASSERT(texture && buffer);
    if (!this->onCopyTextureToBuffer(texture.get(), srcRect, buffer.get(), bufferOffset, bufferRowBytes)) { return false; }
    this->trackResource(std::move(texture));
    this->trackResource(std::move(buffer));
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::copyBufferToTexture(const Buffer* buffer, sk_sp<Texture> texture,
                                        const BufferTextureCopyData* copyData, int count) {
    SkASSERT(buffer && this->isResourceTracked(buffer) && texture && count > 0 && copyData);
    if (!this->onCopyBufferToTexture(buffer, texture.get(), copyData, count)) { return false; }
    this->trackResource(std::move(texture));
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::copyTextureToTexture(sk_sp<Texture> src, SkIRect srcRect,
                                         sk_sp<Texture> dst, SkIPoint dstPoint, int mipLevel) {
    SkASSERT(src && dst);
    if (!skia_rs_graphite_tasks_cb_validate_copy_t2t(src->textureInfo().isProtected() == Protected::kYes,
                                                     dst->textureInfo().isProtected() == Protected::kYes)) {
        SKIA_LOG_E("Can't copy from protected memory to non-protected");
        return false;
    }
    if (!this->onCopyTextureToTexture(src.get(), srcRect, dst.get(), dstPoint, mipLevel)) { return false; }
    this->trackResource(std::move(src));
    this->trackResource(std::move(dst));
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::synchronizeBufferToCpu(sk_sp<Buffer> buffer) {
    SkASSERT(buffer);
    bool didResultInWork = false;
    if (!this->onSynchronizeBufferToCpu(buffer.get(), &didResultInWork)) { return false; }
    if (didResultInWork) {
        this->trackResource(std::move(buffer));
        SkDEBUGCODE(fHasWork = true;)
        fNumPendingCommands++;
    }
    return true;
}

bool CommandBuffer::clearBuffer(const Buffer* buffer, size_t offset, size_t size) {
    SkASSERT(buffer && this->isResourceTracked(buffer));
    if (!this->onClearBuffer(buffer, offset, size)) { return false; }
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::setReplayTranslationAndClip(const SkIVector& translation, const SkIRect& clip,
                                                const SkIRect& renderTargetBounds) {
    fReplayTranslation = translation;
    FfiReplayClipResult res = skia_rs_graphite_tasks_cb_set_replay_translation_and_clip(
            to_rs(translation), to_rs(clip), to_rs(renderTargetBounds));
    fRenderTargetBounds = from_rs(res.render_target_bounds);
    return res.has_intersection;
}

// ============================================================================
// GpuWorkSubmission
// ============================================================================

GpuWorkSubmission::GpuWorkSubmission(std::unique_ptr<CommandBuffer> cmdBuffer, QueueManager* queueManager)
        : GpuWorkSubmission(std::move(cmdBuffer), nullptr, queueManager) {}

GpuWorkSubmission::GpuWorkSubmission(std::unique_ptr<CommandBuffer> cmdBuffer,
                                     std::unique_ptr<CommandBuffer> protectedCmdBuffer,
                                     QueueManager* queueManager)
        : fCommandBuffer(std::move(cmdBuffer))
        , fProtectedCommandBuffer(std::move(protectedCmdBuffer))
        , fQueueManager(queueManager) {
    SkASSERT(!fProtectedCommandBuffer || fProtectedCommandBuffer->buffersToAsyncMapOnSubmit().empty());
    if (fCommandBuffer) {
        SkSpan<const sk_sp<Buffer>> buffers = fCommandBuffer->buffersToAsyncMapOnSubmit();
        if (!buffers.empty()) {
            fOutstandingAsyncMapCounter = sk_make_sp<SkRefCnt>();
            for (auto& buffer : buffers) {
                SkASSERT(!buffer->isUnmappable());
                fOutstandingAsyncMapCounter->ref();
                buffer->asyncMap([](GpuFinishedContext c, CallbackResult) { static_cast<SkRefCnt*>(c)->unref(); },
                                 fOutstandingAsyncMapCounter.get());
            }
        }
    }
}

GpuWorkSubmission::~GpuWorkSubmission() {
    auto cleanup = [this](std::unique_ptr<CommandBuffer>& cb) {
        if (cb) { cb->resetCommandBuffer(); fQueueManager->returnCommandBuffer(std::move(cb)); }
    };
    this->callFinishedProcs(/*success=*/true);
    cleanup(fCommandBuffer);
    cleanup(fProtectedCommandBuffer);
}

bool GpuWorkSubmission::isFinished(const SharedContext* sharedContext) {
    return skia_rs_graphite_tasks_submission_is_finished(
            this->onIsFinished(sharedContext), fOutstandingAsyncMapCounter != nullptr,
            fOutstandingAsyncMapCounter ? fOutstandingAsyncMapCounter->unique() : true);
}

void GpuWorkSubmission::waitUntilFinished(const SharedContext* sharedContext) {
    this->onWaitUntilFinished(sharedContext);
    if (fOutstandingAsyncMapCounter) {
        while (!fOutstandingAsyncMapCounter->unique()) { fQueueManager->tick(); }
    }
}

void GpuWorkSubmission::addFinishedProc(sk_sp<RefCntedCallback> proc) {
    if (proc) { fFinishedProcs.push_back(std::move(proc)); }
}

void GpuWorkSubmission::addFinishedProcs(skia_private::TArray<sk_sp<RefCntedCallback>> procs) {
    for (auto& p : procs) { if (p) { fFinishedProcs.push_back(std::move(p)); } }
}

std::optional<GpuStats> GpuWorkSubmission::gpuStats() const {
    auto u = fCommandBuffer ? fCommandBuffer->gpuStats() : std::nullopt;
    auto p = fProtectedCommandBuffer ? fProtectedCommandBuffer->gpuStats() : std::nullopt;
    auto to_ffi = [](const std::optional<GpuStats>& s) -> ::GpuStats {
        return {s ? s->elapsedTime : 0, s ? s->numOcclusionPassSamples : 0};
    };
    FfiMergedGpuStats m = skia_rs_graphite_tasks_submission_merge_gpu_stats(
            u.has_value(), to_ffi(u), p.has_value(), to_ffi(p));
    if (!m.valid) { return std::nullopt; }
    GpuStats res;
    res.elapsedTime = m.stats.elapsed_time;
    res.numOcclusionPassSamples = m.stats.num_occlusion_pass_samples;
    return res;
}

void GpuWorkSubmission::callFinishedProcs(bool success) {
    std::optional<GpuStats> stats = success ? this->gpuStats() : std::nullopt;
    uint32_t action = skia_rs_graphite_tasks_submission_finished_proc_action(success, stats.has_value());
    if (action == 0) {
        for (auto& p : fFinishedProcs) { p->setFailureResult(); }
    } else if (action == 1) {
        for (auto& p : fFinishedProcs) { if (p->receivesGpuStats()) { p->setStats(*stats); } }
    }
    fFinishedProcs.clear();
}

// ============================================================================
// QueueManager
// ============================================================================

static constexpr int kDefaultOutstandingAllocCnt = 8;

QueueManager::QueueManager(const SharedContext* sharedContext)
        : fSharedContext(sharedContext)
        , fOutstandingSubmissions(sizeof(OutstandingSubmission), kDefaultOutstandingAllocCnt) {}

QueueManager::~QueueManager() {
    for (auto& p : fFinishedProcs) { p->setFailureResult(); }
    fFinishedProcs.clear();
    if (fSharedContext->caps()->allowCpuSync()) {
        this->checkForFinishedWork(SyncToCpu::kYes);
    } else if (!fOutstandingSubmissions.empty()) {
        SK_ABORT("When ContextOptions::fNeverYieldToWebGPU is specified all GPU work "
                 "must be finished before destroying Context.");
    }
}

std::vector<std::unique_ptr<CommandBuffer>>*
QueueManager::getAvailableCommandBufferList(Protected isProtected) {
    return isProtected == Protected::kNo ? &fAvailableCommandBuffers : &fAvailableProtectedCommandBuffers;
}

bool QueueManager::setupCommandBuffer(ResourceProvider* rp, Protected isProtected) {
    auto& cb = (isProtected == Protected::kNo) ? fCurrentCommandBuffer : fCurrentProtectedCommandBuffer;
    if (!cb) {
        auto* list = this->getAvailableCommandBufferList(isProtected);
        if (!list->empty()) {
            cb = std::move(list->back());
            list->pop_back();
            if (!cb->setNewCommandBufferResources()) { cb.reset(); }
        }
    }
    if (!cb) { cb = this->getNewCommandBuffer(rp, isProtected); }
    return cb != nullptr;
}

CommandBuffer* QueueManager::getCurrentCommandBuffer(Protected isProtected) {
    return (isProtected == Protected::kNo) ? fCurrentCommandBuffer.get() : fCurrentProtectedCommandBuffer.get();
}

Protected QueueManager::getDefaultProtectedness() {
    return skgpu::Protected(fSharedContext->caps()->protectedSupport());
}

InsertStatus QueueManager::addRecording(const InsertRecordingInfo& info, Context* context) {
    TRACE_EVENT0_ALWAYS("skia.gpu", "AddRecording");

    GpuStatsFlags activeStatsFlags = GpuStatsFlags::kNone;
    sk_sp<RefCntedCallback> callback;
    if (info.fFinishedWithStatsProc) {
        FfiGpuStatsFlagFilter flt = skia_rs_graphite_tasks_qm_filter_gpu_stats_flags(
                static_cast<uint32_t>(info.fGpuStatsFlags), static_cast<uint32_t>(context->supportedGpuStats()));
        activeStatsFlags = static_cast<GpuStatsFlags>(flt.active);
        if (flt.unsupported != 0) {
            SKIA_LOG_W("Requested GpuStats reporting (0x%x) but not supported by Context.", flt.unsupported);
        }
        callback = RefCntedCallback::Make(info.fFinishedWithStatsProc, info.fFinishedContext);
    } else if (info.fFinishedProc) {
        callback = RefCntedCallback::Make(info.fFinishedProc, info.fFinishedContext);
    }

#define RETURN_FAIL_IF(cond, status, fmt, ...)                          \
    if (cond) {                                                         \
        if (callback) { callback->setFailureResult(); }                 \
        if (info.fRecording) {                                          \
            info.fRecording->priv().setFailureResultForFinishedProcs(); \
            info.fRecording->priv().deinstantiateVolatileLazyProxies(); \
        }                                                               \
        SKIA_LOG_E(fmt, ##__VA_ARGS__);                                 \
        return status;                                                  \
    } do {} while (false)
#define SIMULATE_FAIL(status) \
    RETURN_FAIL_IF(info.fSimulatedStatus == status, status, "Simulating '" #status "' failure")

    RETURN_FAIL_IF(!info.fRecording, InsertStatus::kInvalidRecording, "Cannot insert null Recording");

    uint32_t recorderID = info.fRecording->priv().recorderID();
    if (recorderID != SK_InvalidGenID) {
        uint32_t* recID = fLastAddedRecordingIDs.find(recorderID);
        bool inOrder = skia_rs_graphite_tasks_qm_check_recording_order(
                recorderID, recID != nullptr, recID ? *recID : 0, info.fRecording->priv().uniqueID());
        RETURN_FAIL_IF(!inOrder, InsertStatus::kOutOfOrderRecording, "Recordings are expected to be replayed in order");
        fLastAddedRecordingIDs.set(recorderID, info.fRecording->priv().uniqueID());
    }

    RETURN_FAIL_IF(info.fTargetSurface && !asSB(info.fTargetSurface)->isGraphiteBacked(),
                   InsertStatus::kInvalidRecording,
                   "Target surface passed into addRecording call is not Graphite-backed");
    SIMULATE_FAIL(InsertStatus::kInvalidRecording);

    auto rp = context->priv().resourceProvider();
    RETURN_FAIL_IF(!this->setupCommandBuffer(rp, fSharedContext->isProtected()),
                   InsertStatus::kAddCommandsFailed, "CommandBuffer creation failed");

    TextureProxy* deferredTargetProxy = info.fRecording->priv().deferredTargetProxy();
    AutoDeinstantiateTextureProxy autoDeinstantiateTargetProxy(deferredTargetProxy);
    const Texture* replayTarget = nullptr;
    if (deferredTargetProxy) {
        RETURN_FAIL_IF(!info.fTargetSurface, InsertStatus::kPromiseImageInstantiationFailed,
                       "No surface provided to instantiate deferred replay target");
        replayTarget = info.fRecording->priv().setupDeferredTarget(
                rp, static_cast<Surface*>(info.fTargetSurface), info.fTargetTranslation, info.fTargetClip);
        RETURN_FAIL_IF(!replayTarget, InsertStatus::kPromiseImageInstantiationFailed,
                       "Failed to set up deferred replay target");
    }

    RETURN_FAIL_IF(info.fRecording->priv().hasNonVolatileLazyProxies() &&
                   !info.fRecording->priv().instantiateNonVolatileLazyProxies(rp),
                   InsertStatus::kPromiseImageInstantiationFailed,
                   "Non-volatile PromiseImage instantiation has failed");
    RETURN_FAIL_IF(info.fRecording->priv().hasVolatileLazyProxies() &&
                   !info.fRecording->priv().instantiateVolatileLazyProxies(rp),
                   InsertStatus::kPromiseImageInstantiationFailed,
                   "Volitile PromiseImage instantiation has failed");
    SIMULATE_FAIL(InsertStatus::kPromiseImageInstantiationFailed);

    CommandBuffer* activeCB = this->getCurrentCommandBuffer(fSharedContext->isProtected());
    if (activeStatsFlags != GpuStatsFlags::kNone && !activeCB->startStatsQuery(activeStatsFlags)) {
        activeStatsFlags = GpuStatsFlags::kNone;
    }
    activeCB->addWaitSemaphores(info.fNumWaitSemaphores, info.fWaitSemaphores);
    if (!info.fRecording->priv().addCommands(context, activeCB, replayTarget, info.fTargetTranslation, info.fTargetClip)) {
        std::string failureMsg;
        const bool validPipelines = info.fRecording->priv().taskList()->visitPipelines(
                [&failureMsg](const GraphicsPipeline* p) {
                    if (auto f = p->didAsyncCompilationFail()) { failureMsg = *f; return false; }
                    return true;
                });
        RETURN_FAIL_IF(validPipelines, InsertStatus::kAddCommandsFailed,
                       "Adding Recording commands to the CommandBuffer has failed");
        RETURN_FAIL_IF(true, InsertStatus(InsertStatus::kAsyncShaderCompilesFailed, std::move(failureMsg)),
                       "Async pipeline compiles failed, unable to add Recording commands");
    }
    SIMULATE_FAIL(InsertStatus::kAddCommandsFailed);
    SIMULATE_FAIL(InsertStatus::kAsyncShaderCompilesFailed);

    if (activeCB) {
        activeCB->addSignalSemaphores(info.fNumSignalSemaphores, info.fSignalSemaphores);
        if (info.fTargetTextureState) {
            activeCB->prepareSurfaceForStateUpdate(info.fTargetSurface, info.fTargetTextureState);
        }
        if (activeStatsFlags != GpuStatsFlags::kNone) { activeCB->endStatsQuery(activeStatsFlags); }
    }

    info.fRecording->priv().moveFinishedProcsTo(fFinishedProcs);
    if (callback) { fFinishedProcs.push_back(std::move(callback)); }
    info.fRecording->priv().deinstantiateVolatileLazyProxies();

    SkASSERT(info.fSimulatedStatus == InsertStatus::kSuccess);
    return InsertStatus(InsertStatus::kSuccess, activeCB->numPendingCommands(), activeCB->numPendingPasses());
#undef SIMULATE_FAIL
#undef RETURN_FAIL_IF
}

bool QueueManager::addTask(Task* task, Context* context, Protected isProtected) {
    SkASSERT(task);
    if (!task) { SKIA_LOG_E("No valid Task passed into addTask call"); return false; }
    if (!this->setupCommandBuffer(context->priv().resourceProvider(), isProtected)) {
        SKIA_LOG_E("CommandBuffer creation failed");
        return false;
    }
    if (task->addCommands(context, this->getCurrentCommandBuffer(isProtected), {}) == Task::Status::kFail) {
        SKIA_LOG_E("Adding Task commands to the CommandBuffer has failed");
        return false;
    }
    return true;
}

bool QueueManager::addFinishInfo(const InsertFinishInfo& info, ResourceProvider* rp,
                                 SkSpan<const sk_sp<Buffer>> buffersToAsyncMap) {
    sk_sp<RefCntedCallback> cb = info.fFinishedProc
            ? RefCntedCallback::Make(info.fFinishedProc, info.fFinishedContext) : nullptr;
    if (!this->setupCommandBuffer(rp, this->getDefaultProtectedness())) {
        if (cb) { cb->setFailureResult(); }
        SKIA_LOG_E("CommandBuffer creation failed");
        return false;
    }
    if (cb) { fFinishedProcs.push_back(std::move(cb)); }
    this->getCurrentCommandBuffer(this->getDefaultProtectedness())->addBuffersToAsyncMapOnSubmit(buffersToAsyncMap);
    return true;
}

bool QueueManager::prepareBackendTextureForStateUpdate(const BackendTexture& texture,
                                                       const skgpu::MutableTextureState* newState,
                                                       ResourceProvider* rp) {
    if (!this->setupCommandBuffer(rp, texture.info().isProtected())) {
        SKIA_LOG_E("CommandBuffer creation failed");
        return false;
    }
    this->getCurrentCommandBuffer(texture.info().isProtected())->prepareBackendTextureForStateUpdate(texture, newState);
    return true;
}

bool QueueManager::submitToGpu(const SubmitInfo& submitInfo) {
    TRACE_EVENT0_ALWAYS("skia.gpu", "SubmitToGPU");
    sk_sp<RefCntedCallback> cb = submitInfo.fFinishedProc
            ? RefCntedCallback::Make(submitInfo.fFinishedProc, submitInfo.fFinishedContext) : nullptr;

    uint32_t disp = skia_rs_graphite_tasks_qm_decide_submit(
            fCurrentCommandBuffer != nullptr, fCurrentProtectedCommandBuffer != nullptr,
            cb != nullptr, !fOutstandingSubmissions.empty());
    if (disp == 0) { SKIA_LOG_D("Submit called with no active command buffer!"); return true; }
    if (disp == 1) {
        (*static_cast<OutstandingSubmission*>(fOutstandingSubmissions.back()))->addFinishedProc(std::move(cb));
        return true;
    }
    if (disp == 2) { return true; }

    if (cb) { fFinishedProcs.push_back(std::move(cb)); }
    auto submission = this->onSubmitToGpu(submitInfo);
    if (!submission) {
        for (auto& p : fFinishedProcs) { p->setFailureResult(); }
        fFinishedProcs.clear();
        return false;
    }
    submission->addFinishedProcs(std::move(fFinishedProcs));
    new (fOutstandingSubmissions.push_back()) OutstandingSubmission(std::move(submission));
    return true;
}

bool QueueManager::hasUnfinishedGpuWork() { return !fOutstandingSubmissions.empty(); }

bool QueueManager::hasPendingGPUWork() const {
    return skia_rs_graphite_tasks_qm_has_pending_work(
            fCurrentCommandBuffer != nullptr, fCurrentProtectedCommandBuffer != nullptr);
}

void QueueManager::checkForFinishedWork(SyncToCpu sync) {
    TRACE_EVENT1("skia.gpu", TRACE_FUNC, "sync", sync == SyncToCpu::kYes);
    if (sync == SyncToCpu::kYes) {
        SkASSERT(fSharedContext->caps()->allowCpuSync());
        if (auto* back = static_cast<OutstandingSubmission*>(fOutstandingSubmissions.back())) {
            (*back)->waitUntilFinished(fSharedContext);
        }
    }
    for (auto* front = static_cast<OutstandingSubmission*>(fOutstandingSubmissions.front());
         front && (*front)->isFinished(fSharedContext);
         front = static_cast<OutstandingSubmission*>(fOutstandingSubmissions.front())) {
        fOutstandingSubmissions.pop_front();
        front->~OutstandingSubmission();
    }
    SkASSERT(sync == SyncToCpu::kNo || fOutstandingSubmissions.empty());
}

void QueueManager::returnCommandBuffer(std::unique_ptr<CommandBuffer> cb) {
    this->getAvailableCommandBufferList(cb->isProtected())->push_back(std::move(cb));
}

void QueueManager::addUploadBufferManagerRefs(UploadBufferManager* uploadManager, ResourceProvider* rp) {
    this->setupCommandBuffer(rp, Protected::kNo);
    SkASSERT(fCurrentCommandBuffer);
    uploadManager->transferToCommandBuffer(fCurrentCommandBuffer.get());
}

}  // namespace skgpu::graphite
