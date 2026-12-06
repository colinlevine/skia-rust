/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-tasks` (ClearBuffers, Compute, Copy, Draw, RenderPass, Sync, TaskList, Upload).

#include "src/gpu/graphite/task/ClearBuffersTask.h"
#include "src/gpu/graphite/task/ComputeTask.h"
#include "src/gpu/graphite/task/CopyTask.h"
#include "src/gpu/graphite/task/DrawTask.h"
#include "src/gpu/graphite/task/RenderPassTask.h"
#include "src/gpu/graphite/task/SynchronizeToCpuTask.h"
#include "src/gpu/graphite/task/TaskList.h"
#include "src/gpu/graphite/task/UploadTask.h"

#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"
#include "include/private/SkTemplates.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkTraceEvent.h"  // IWYU pragma: keep
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/ComputePipeline.h"  // IWYU pragma: keep
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/Sampler.h"  // IWYU pragma: keep
#include "src/gpu/graphite/ScratchResourceManager.h"
#include "src/gpu/graphite/Texture.h"  // IWYU pragma: keep
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureProxyView.h"
#include "src/gpu/graphite/buffer/Buffer.h"
#include "src/gpu/graphite/buffer/UploadBufferManager.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"
#include "src/gpu/graphite/draw/DrawPass.h"
#include "src/rust_bridge/gen/skia_rs_graphite_tasks.h"

#include <cstdint>
#include <utility>
#include <vector>

namespace {

static_assert(static_cast<uint32_t>(skgpu::graphite::Task::Status::kSuccess) == 0 &&
              static_cast<uint32_t>(skgpu::graphite::Task::Status::kFail) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kExact) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kMSAARenderArea) == 2);

#ifndef SKIA_RS_U_FfiIRect_anonymous_to_rs_const_SkIRect_02e516
#define SKIA_RS_U_FfiIRect_anonymous_to_rs_const_SkIRect_02e516
inline FfiIRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_const_FfiIRect_a12f75
#define SKIA_RS_U_SkIRect_anonymous_from_rs_const_FfiIRect_a12f75
inline SkIRect from_rs(const FfiIRect& r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#endif
inline FfiIPoint to_rs(const SkIPoint& p) { return {p.fX, p.fY}; }
inline SkIPoint from_rs(const FfiIPoint& p) { return {p.x, p.y}; }
inline FfiISize to_rs(const SkISize& s) { return {s.fWidth, s.fHeight}; }
inline SkISize from_rs(const FfiISize& s) { return {s.width, s.height}; }

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// ClearBuffersTask & SynchronizeToCpuTask
// ============================================================================

sk_sp<ClearBuffersTask> ClearBuffersTask::Make(skia_private::TArray<BindBufferInfo> clearList) {
    return sk_sp<ClearBuffersTask>(new ClearBuffersTask(std::move(clearList)));
}
ClearBuffersTask::~ClearBuffersTask() = default;

Task::Status ClearBuffersTask::addCommands(Context*, CommandBuffer* cb, ReplayTargetData) {
    bool ok = true;
    for (const auto& c : fClearList) { ok &= cb->clearBuffer(c.fBuffer, c.fOffset, c.fSize); }
    return static_cast<Status>(skia_rs_graphite_tasks_clear_buffers_status(ok));
}

sk_sp<SynchronizeToCpuTask> SynchronizeToCpuTask::Make(sk_sp<Buffer> buffer) {
    return sk_sp<SynchronizeToCpuTask>(new SynchronizeToCpuTask(std::move(buffer)));
}
SynchronizeToCpuTask::~SynchronizeToCpuTask() = default;

Task::Status SynchronizeToCpuTask::addCommands(Context*, CommandBuffer* cb, ReplayTargetData) {
    return static_cast<Status>(skia_rs_graphite_tasks_sync_to_cpu_status(
            cb->synchronizeBufferToCpu(std::move(fBuffer))));
}

// ============================================================================
// ComputeTask
// ============================================================================

sk_sp<ComputeTask> ComputeTask::Make(DispatchGroupList dispatchGroups) {
    return sk_sp<ComputeTask>(new ComputeTask(std::move(dispatchGroups)));
}

ComputeTask::ComputeTask(DispatchGroupList dispatchGroups)
        : fDispatchGroups(std::move(dispatchGroups)), fChildTasks(fDispatchGroups.size()) {
    for (auto& group : fDispatchGroups) { fChildTasks.push_back(group->snapChildTask()); }
}
ComputeTask::~ComputeTask() = default;

Task::Status ComputeTask::prepareResources(ResourceProvider* provider, ScratchResourceManager* scratchManager,
                                           sk_sp<const RuntimeEffectDictionary> rtd) {
    for (auto& child : fChildTasks) {
        if (!child) { continue; }
        Status s = child->prepareResources(provider, scratchManager, rtd);
        if (s == Status::kFail) { return Status::kFail; }
        if (s == Status::kDiscard) { child.reset(); }
    }
    for (const auto& group : fDispatchGroups) {
        if (!group->prepareResources(provider)) { return Status::kFail; }
    }
    return Status::kSuccess;
}

Task::Status ComputeTask::addCommands(Context* ctx, CommandBuffer* cb, ReplayTargetData rtd) {
    if (fDispatchGroups.empty()) { return Status::kDiscard; }
    SkASSERT(fDispatchGroups.size() == fChildTasks.size());

    skia_private::STArray<8, bool> hasChild;
    hasChild.reserve_exact(fChildTasks.size());
    for (const auto& c : fChildTasks) { hasChild.push_back(c != nullptr); }

    const size_t n = static_cast<size_t>(fDispatchGroups.size());
    size_t stepCount = skia_rs_graphite_tasks_compute_task_plan_steps(hasChild.data(), n, nullptr, 0);
    skia_private::STArray<16, FfiComputeTaskStep> steps(static_cast<int>(stepCount));
    steps.resize(static_cast<int>(stepCount));
    skia_rs_graphite_tasks_compute_task_plan_steps(hasChild.data(), n, steps.data(), stepCount);

    for (const FfiComputeTaskStep& step : steps) {
        if (step.is_child_task) {
            Status s = fChildTasks[static_cast<int>(step.index_or_start)]->addCommands(ctx, cb, rtd);
            if (s == Status::kFail) { return Status::kFail; }
            if (s == Status::kDiscard) { fChildTasks[static_cast<int>(step.index_or_start)].reset(); }
        } else if (!cb->addComputePass({&fDispatchGroups[static_cast<int>(step.index_or_start)], step.count})) {
            return Status::kFail;
        }
    }
    return Status::kSuccess;
}

// ============================================================================
// CopyTask
// ============================================================================

sk_sp<CopyBufferToBufferTask> CopyBufferToBufferTask::Make(const Buffer* srcBuffer, size_t srcOffset,
                                                           sk_sp<Buffer> dstBuffer, size_t dstOffset, size_t size) {
    SkASSERT(srcBuffer && dstBuffer);
    SkASSERT(skia_rs_graphite_tasks_copy_b2b_validate_bounds(
            srcBuffer->size(), srcOffset, dstBuffer->size(), dstOffset, size));
    return sk_sp<CopyBufferToBufferTask>(new CopyBufferToBufferTask(
            srcBuffer, srcOffset, std::move(dstBuffer), dstOffset, size));
}

CopyBufferToBufferTask::CopyBufferToBufferTask(const Buffer* srcBuffer, size_t srcOffset,
                                               sk_sp<Buffer> dstBuffer, size_t dstOffset, size_t size)
        : fSrcBuffer(srcBuffer), fSrcOffset(srcOffset), fDstBuffer(std::move(dstBuffer))
        , fDstOffset(dstOffset), fSize(size) {}
CopyBufferToBufferTask::~CopyBufferToBufferTask() = default;

Task::Status CopyBufferToBufferTask::prepareResources(ResourceProvider*, ScratchResourceManager*,
                                                      sk_sp<const RuntimeEffectDictionary>) {
    return Status::kSuccess;
}

Task::Status CopyBufferToBufferTask::addCommands(Context*, CommandBuffer* cb, ReplayTargetData) {
    return static_cast<Status>(skia_rs_graphite_tasks_status_from_bool(
            cb->copyBufferToBuffer(fSrcBuffer, fSrcOffset, fDstBuffer, fDstOffset, fSize)));
}

sk_sp<CopyTextureToBufferTask> CopyTextureToBufferTask::Make(sk_sp<TextureProxy> textureProxy, SkIRect srcRect,
                                                             sk_sp<Buffer> buffer, size_t bufferOffset,
                                                             size_t bufferRowBytes) {
    if (!textureProxy) { return nullptr; }
    return sk_sp<CopyTextureToBufferTask>(new CopyTextureToBufferTask(
            std::move(textureProxy), srcRect, std::move(buffer), bufferOffset, bufferRowBytes));
}

CopyTextureToBufferTask::CopyTextureToBufferTask(sk_sp<TextureProxy> textureProxy, SkIRect srcRect,
                                                 sk_sp<Buffer> buffer, size_t bufferOffset, size_t bufferRowBytes)
        : fTextureProxy(std::move(textureProxy)), fSrcRect(srcRect), fBuffer(std::move(buffer))
        , fBufferOffset(bufferOffset), fBufferRowBytes(bufferRowBytes) {}
CopyTextureToBufferTask::~CopyTextureToBufferTask() = default;

Task::Status CopyTextureToBufferTask::prepareResources(ResourceProvider*, ScratchResourceManager*,
                                                       sk_sp<const RuntimeEffectDictionary>) {
    SkASSERT(fTextureProxy->isInstantiated() || fTextureProxy->isLazy());
    return Status::kSuccess;
}

Task::Status CopyTextureToBufferTask::addCommands(Context*, CommandBuffer* cb, ReplayTargetData) {
    return static_cast<Status>(skia_rs_graphite_tasks_status_from_bool(
            cb->copyTextureToBuffer(fTextureProxy->refTexture(), fSrcRect, std::move(fBuffer),
                                    fBufferOffset, fBufferRowBytes)));
}

sk_sp<CopyTextureToTextureTask> CopyTextureToTextureTask::Make(sk_sp<TextureProxy> srcProxy, SkIRect srcRect,
                                                               sk_sp<TextureProxy> dstProxy, SkIPoint dstPoint,
                                                               int dstLevel) {
    if (!srcProxy || !dstProxy) { return nullptr; }
    TextureFormat srcFmt = srcProxy->format(), dstFmt = dstProxy->format();
    if (!skia_rs_graphite_tasks_copy_t2t_validate(true, true, static_cast<uint8_t>(srcFmt),
                                                  static_cast<uint8_t>(dstFmt))) {
        SKIA_LOG_E("Unable to copy between textures of different formats, src = %s, dst = %s",
                   TextureFormatName(srcFmt), TextureFormatName(dstFmt));
        return nullptr;
    }
    return sk_sp<CopyTextureToTextureTask>(new CopyTextureToTextureTask(
            std::move(srcProxy), srcRect, std::move(dstProxy), dstPoint, dstLevel));
}

CopyTextureToTextureTask::CopyTextureToTextureTask(sk_sp<TextureProxy> srcProxy, SkIRect srcRect,
                                                   sk_sp<TextureProxy> dstProxy, SkIPoint dstPoint, int dstLevel)
        : fSrcProxy(std::move(srcProxy)), fSrcRect(srcRect), fDstProxy(std::move(dstProxy))
        , fDstPoint(dstPoint), fDstLevel(dstLevel) {}
CopyTextureToTextureTask::~CopyTextureToTextureTask() = default;

Task::Status CopyTextureToTextureTask::prepareResources(ResourceProvider* rp, ScratchResourceManager*,
                                                        sk_sp<const RuntimeEffectDictionary>) {
    if (!TextureProxy::InstantiateIfNotLazy(rp, fDstProxy.get())) {
        SKIA_LOG_E("Could not instantiate dst texture proxy for CopyTextureToTextureTask!");
        return Status::kFail;
    }
    return Status::kSuccess;
}

Task::Status CopyTextureToTextureTask::addCommands(Context*, CommandBuffer* cb, ReplayTargetData) {
    SkASSERT(fSrcProxy->isInstantiated());
    return static_cast<Status>(skia_rs_graphite_tasks_status_from_bool(
            cb->copyTextureToTexture(fSrcProxy->refTexture(), fSrcRect, fDstProxy->refTexture(), fDstPoint, fDstLevel)));
}

// ============================================================================
// DrawTask
// ============================================================================

DrawTask::DrawTask(sk_sp<TextureProxy> target) : fTarget(std::move(target)) {}
DrawTask::~DrawTask() = default;

Task::Status DrawTask::prepareResources(ResourceProvider* rp, ScratchResourceManager* sm,
                                        sk_sp<const RuntimeEffectDictionary> rteDict) {
    FfiDrawTaskPrepareDecision d = skia_rs_graphite_tasks_draw_task_prepare_decision(
            sm->pendingReadCount(fTarget.get()), fPrepared);
    if (d.mark_resource_in_use) {
        SkASSERT(!fTarget->isLazy());
        sm->markResourceInUse(this);
        if (d.discard_already_prepared) {
            SkASSERT(fTarget->isInstantiated());
            return Status::kDiscard;
        }
    } else {
        SkASSERT(!fPrepared);
    }
    fPrepared = true;
    return fChildTasks.prepareResources(rp, sm, rteDict);
}

void DrawTask::onUseCompleted(ScratchResourceManager* sm) {
    SkASSERT(!fTarget->isLazy() && fTarget->isInstantiated() && sm->pendingReadCount(fTarget.get()) > 0);
    if (sm->removePendingRead(fTarget.get())) { sm->returnTexture(fTarget->refTexture()); }
}

Task::Status DrawTask::addCommands(Context* ctx, CommandBuffer* cb, ReplayTargetData rt) {
    SkASSERT(fTarget->isInstantiated());
    return fChildTasks.addCommands(ctx, cb, rt);
}

// ============================================================================
// RenderPassTask
// ============================================================================

sk_sp<RenderPassTask> RenderPassTask::Make(DrawPassList passes, const RenderPassDesc& desc,
                                           sk_sp<TextureProxy> target, sk_sp<TextureProxy> dstCopy,
                                           SkIRect dstReadBounds) {
    SkASSERT(passes.size() == 1);
    SkASSERT(!dstCopy || (dstCopy->dimensions().width() >= dstReadBounds.width() &&
                          dstCopy->dimensions().height() >= dstReadBounds.height()));
    if (!target) { return nullptr; }

    if (desc.fColorResolveAttachment.fFormat != TextureFormat::kUnsupported) {
        SkASSERT(desc.fColorResolveAttachment.isCompatible(target->textureInfo()) &&
                 desc.fColorResolveAttachment.fSampleCount == SampleCount::k1 &&
                 !TextureFormatIsDepthOrStencil(desc.fColorResolveAttachment.fFormat) &&
                 desc.fColorAttachment.fFormat == desc.fColorResolveAttachment.fFormat &&
                 desc.fColorAttachment.fSampleCount > SampleCount::k1 &&
                 desc.fSampleCount == desc.fColorAttachment.fSampleCount);
    } else {
        SkASSERT(desc.fColorAttachment.isCompatible(target->textureInfo()) &&
                 (desc.fColorAttachment.fSampleCount == desc.fSampleCount ||
                  (desc.fColorAttachment.fSampleCount == SampleCount::k1 && desc.fSampleCount > SampleCount::k1)));
    }
    if (desc.fDepthStencilAttachment.fFormat != TextureFormat::kUnsupported) {
        SkASSERT(TextureFormatIsDepthOrStencil(desc.fDepthStencilAttachment.fFormat) &&
                 desc.fDepthStencilAttachment.fSampleCount == desc.fSampleCount);
    }
    return sk_sp<RenderPassTask>(new RenderPassTask(
            std::move(passes), desc, std::move(target), std::move(dstCopy), dstReadBounds));
}

RenderPassTask::RenderPassTask(DrawPassList passes, const RenderPassDesc& desc, sk_sp<TextureProxy> target,
                               sk_sp<TextureProxy> dstCopy, SkIRect dstReadBounds)
        : fDrawPasses(std::move(passes)), fRenderPassDesc(desc), fTarget(std::move(target))
        , fDstCopy(std::move(dstCopy)), fDstReadBounds(dstReadBounds) {}
RenderPassTask::~RenderPassTask() = default;

Task::Status RenderPassTask::prepareResources(ResourceProvider* rp, ScratchResourceManager* sm,
                                              sk_sp<const RuntimeEffectDictionary> runtimeDict) {
    SkASSERT(fTarget && rp);
    bool instantiated = sm->pendingReadCount(fTarget.get()) == 0
            ? TextureProxy::InstantiateIfNotLazy(rp, fTarget.get())
            : TextureProxy::InstantiateIfNotLazy(sm, fTarget.get());
    if (!instantiated) {
        SKIA_LOG_W("Failed to instantiate RenderPassTask target. Will not create renderpass!");
        SKIA_LOG_W("Dimensions are (%d, %d).", fTarget->dimensions().width(), fTarget->dimensions().height());
        return Status::kFail;
    }
    SkASSERT(fDrawPasses.size() == 1);
    for (const auto& drawPass : fDrawPasses) {
        if (!drawPass->prepareResources(rp, runtimeDict, fRenderPassDesc)) { return Status::kFail; }
    }
    sm->notifyResourcesConsumed();
    return Status::kSuccess;
}

Task::Status RenderPassTask::addCommands(Context* context, CommandBuffer* cb, ReplayTargetData replayData) {
    const Caps* caps = context->priv().caps();
    SkASSERT(fTarget && fTarget->isInstantiated() && (!fDstCopy || fDstCopy->isInstantiated()) && fDrawPasses.size() == 1);

    const bool hasResolve = fRenderPassDesc.fColorResolveAttachment.fFormat != TextureFormat::kUnsupported;
    FfiRenderPassTaskAddCommandsPlan plan = skia_rs_graphite_tasks_render_pass_task_plan_add_commands(
            fTarget->texture() == replayData.fTarget, to_rs(replayData.fTranslation), to_rs(replayData.fClip),
            to_rs(fTarget->dimensions()), to_rs(fDrawPasses[0]->bounds()), hasResolve,
            static_cast<uint8_t>(fRenderPassDesc.fColorAttachment.fLoadOp),
            static_cast<uint8_t>(caps->attachmentSizePolicy()));

    ResourceProvider* rp = context->priv().resourceProvider();
    sk_sp<Texture> colorAttachment, resolveAttachment;
    if (hasResolve) {
        TextureInfo colorInfo = caps->getDefaultAttachmentTextureInfo(
                fRenderPassDesc.fColorAttachment, fTarget->isProtected(), Discardable::kYes);
        colorAttachment = rp->findOrCreateShareableTexture(from_rs(plan.msaa_size), colorInfo, "DiscardableMSAAAttachment");
        if (!colorAttachment) {
            SKIA_LOG_W("Could not get Color attachment for RenderPassTask");
            return Status::kFail;
        }
        resolveAttachment = fTarget->refTexture();
    } else {
        colorAttachment = fTarget->refTexture();
    }

    sk_sp<Texture> depthStencilAttachment;
    if (fRenderPassDesc.fDepthStencilAttachment.fFormat != TextureFormat::kUnsupported) {
        SkASSERT(!caps->avoidDepthMode());
        TextureInfo dsInfo = caps->getDefaultAttachmentTextureInfo(
                fRenderPassDesc.fDepthStencilAttachment, fTarget->isProtected(), Discardable::kYes);
        SkISize baseDims = caps->getDepthAttachmentDimensions(
                colorAttachment->textureInfo(), colorAttachment->dimensions());
        SkISize dims = from_rs(skia_rs_graphite_tasks_render_pass_task_depth_dims(
                to_rs(baseDims), static_cast<uint8_t>(caps->attachmentSizePolicy())));
        depthStencilAttachment = rp->findOrCreateShareableTexture(dims, dsInfo, "DepthStencilAttachment");
        if (!depthStencilAttachment) {
            SKIA_LOG_W("Could not get DepthStencil attachment for RenderPassTask");
            return Status::kFail;
        }
    }

    if (!cb->setReplayTranslationAndClip(from_rs(plan.adjusted_replay_translation),
                                         from_rs(plan.replay_clip), from_rs(plan.render_target_bounds))) {
        return Status::kSuccess;
    }
    return static_cast<Status>(skia_rs_graphite_tasks_status_from_bool(cb->addRenderPass(
            fRenderPassDesc, std::move(colorAttachment), std::move(resolveAttachment),
            std::move(depthStencilAttachment), fDstCopy ? fDstCopy->texture() : nullptr,
            fDstReadBounds, from_rs(plan.resolve_offset), fTarget->dimensions(), fDrawPasses)));
}

bool RenderPassTask::visitPipelines(const std::function<bool(const GraphicsPipeline*)>& visitor) {
    for (const auto& pass : fDrawPasses) {
        for (const GraphicsPipelineHandle& h : pass->pipelineHandles()) {
            if (!visitor(h.pipelineOrNull().get())) { return false; }
        }
    }
    return true;
}

bool RenderPassTask::visitProxies(const std::function<bool(const TextureProxy*)>& visitor, bool readsOnly) {
    for (const auto& pass : fDrawPasses) {
        for (const sk_sp<TextureProxy>& proxy : pass->sampledTextures()) {
            if (!visitor(proxy.get())) { return false; }
        }
        if ((pass->storageFallbackTexture() && !visitor(pass->storageFallbackTexture())) ||
            (fDstCopy && !visitor(fDstCopy.get())) ||
            (!readsOnly && fTarget && !visitor(fTarget.get()))) {
            return false;
        }
    }
    return true;
}

// ============================================================================
// TaskList
// ============================================================================

using Status = Task::Status;

template <typename Fn>
Status TaskList::visitTasks(Fn fn) {
    size_t discardCount = 0;
    for (sk_sp<Task>& task : fTasks) {
        if (!task) { discardCount++; continue; }
        Status status = fn(task.get());
        if (status == Status::kFail) {
            return static_cast<Status>(skia_rs_graphite_tasks_task_list_finish(
                    static_cast<size_t>(fTasks.size()), discardCount, true));
        }
        if (status == Status::kDiscard) { task.reset(); discardCount++; }
    }
    return static_cast<Status>(skia_rs_graphite_tasks_task_list_finish(
            static_cast<size_t>(fTasks.size()), discardCount, false));
}

Status TaskList::prepareResources(ResourceProvider* rp, ScratchResourceManager* sm,
                                  sk_sp<const RuntimeEffectDictionary> rtd) {
    TRACE_EVENT1("skia.gpu", TRACE_FUNC, "# tasks", fTasks.size());
    sm->pushScope();
    Status status = this->visitTasks([&](Task* t) { return t->prepareResources(rp, sm, rtd); });
    sm->popScope();
    return status;
}

Status TaskList::addCommands(Context* ctx, CommandBuffer* cb, Task::ReplayTargetData rd) {
    TRACE_EVENT1("skia.gpu", TRACE_FUNC, "# tasks", fTasks.size());
    return this->visitTasks([&](Task* t) { return t->addCommands(ctx, cb, rd); });
}

bool TaskList::visitPipelines(const std::function<bool(const GraphicsPipeline*)>& visitor) {
    return this->visitTasks([&](Task* t) {
        return t->visitPipelines(visitor) ? Status::kSuccess : Status::kFail;
    }) != Status::kFail;
}

bool TaskList::visitProxies(const std::function<bool(const TextureProxy*)>& visitor, bool readsOnly) {
    return this->visitTasks([&](Task* t) {
        return t->visitProxies(visitor, readsOnly) ? Status::kSuccess : Status::kFail;
    }) != Status::kFail;
}

#if defined(SK_DUMP_TASKS)
void TaskList::visit(const std::function<void(const Task* task, bool isLast)>& visitor) const {
    skia_private::STArray<16, bool> present;
    present.reserve_exact(fTasks.size());
    for (const auto& t : fTasks) { present.push_back(t != nullptr); }
    int32_t lastIdx = skia_rs_graphite_tasks_task_list_find_last_non_null(
            present.data(), static_cast<size_t>(present.size()));
    const Task* last = (lastIdx >= 0) ? fTasks[lastIdx].get() : nullptr;
    for (const auto& t : fTasks) {
        if (t) { visitor(t.get(), t.get() == last); }
    }
}
#endif

// ============================================================================
// UploadTask
// ============================================================================

std::pair<size_t, size_t> compute_combined_buffer_size(
        const Caps* caps, TextureFormat format, int mipLevelCount, const SkISize& baseDimensions,
        skia_private::TArray<std::pair<size_t, size_t>>* levelOffsetsAndRowBytes) {
    SkASSERT(levelOffsetsAndRowBytes && levelOffsetsAndRowBytes->empty() && mipLevelCount >= 1);
    skia_private::STArray<16, FfiLevelOffsetRowBytes> levels;
    levels.resize(mipLevelCount);
    FfiCombinedBufferPlan plan = skia_rs_graphite_tasks_upload_compute_combined_buffer_size(
            caps->requiredTransferBufferAlignment(), caps->getAlignedTextureDataRowBytes(1, 1),
            TextureFormatBytesPerBlock(format), static_cast<int32_t>(TextureFormatCompressionType(format)),
            static_cast<size_t>(mipLevelCount), to_rs(baseDimensions),
            levels.data(), static_cast<size_t>(levels.size()));
    if (plan.levels_len == 0) {
        levelOffsetsAndRowBytes->clear();
        return {0, plan.min_alignment};
    }
    for (size_t i = 0; i < plan.levels_len; ++i) {
        levelOffsetsAndRowBytes->push_back({levels[static_cast<int>(i)].offset, levels[static_cast<int>(i)].row_bytes});
    }
    SkASSERT(levelOffsetsAndRowBytes->size() == mipLevelCount && plan.combined_size % plan.min_alignment == 0);
    return {plan.combined_size, plan.min_alignment};
}

UploadSource::UploadSource(TextureProxyView view) : fView(std::move(view)) {}
UploadSource::UploadSource(UploadSource&&) = default;
UploadSource& UploadSource::operator=(UploadSource&&) = default;
UploadSource::~UploadSource() = default;

UploadSource UploadSource::Make(const Caps*, const TextureProxyView& dstView,
                                const SkColorInfo& srcColorInfo, const SkColorInfo& dstColorInfo,
                                SkSpan<const MipLevel> levels, const SkIRect& dstRect) {
    if (!skia_rs_graphite_tasks_upload_validate_source(
                to_rs(dstRect), dstView.proxy()->isFullyLazy(), to_rs(dstView.dimensions()),
                dstView.mipmapped() == Mipmapped::kYes, levels.size())) {
        return Invalid();
    }
    SkColorSpaceXformSteps csSteps{srcColorInfo.colorSpace(), srcColorInfo.alphaType(),
                                   dstColorInfo.colorSpace(), dstColorInfo.alphaType()};
    auto xferFn = TextureFormatXferFn::MakeCpuToGpu(srcColorInfo.colorType(), csSteps,
                                                    dstView.proxy()->format(), dstView.swizzle());
    if (!xferFn) { return Invalid(); }

    UploadSource source{std::move(dstView)};
    for (const MipLevel& lvl : levels) {
        if (!lvl.fPixels) { return Invalid(); }
        source.fLevels.push_back(lvl);
    }
    source.fDstRect = dstRect;
    source.fXferFn = xferFn;
    return source;
}

UploadSource UploadSource::MakeCompressed(const Caps*, sk_sp<TextureProxy> textureProxy,
                                          const void* data, size_t dataSize) {
    if (!data) { return Invalid(); }
    const SkISize dimensions = textureProxy->dimensions();
    skia_private::STArray<32, FfiLevelOffsetRowBytes> levelBuf;
    levelBuf.resize(32);
    size_t mipLevelCount = 0;
    if (!skia_rs_graphite_tasks_upload_plan_compressed_levels(
                static_cast<int32_t>(TextureFormatCompressionType(textureProxy->format())),
                to_rs(dimensions), textureProxy->mipmapped() == Mipmapped::kYes, dataSize,
                levelBuf.data(), static_cast<size_t>(levelBuf.size()), &mipLevelCount)) {
        return Invalid();
    }

    auto xferFn = TextureFormatXferFn::MakeIdentity(textureProxy->format());
    SkASSERT(xferFn.has_value());
    UploadSource source{TextureProxyView(textureProxy)};
    source.fLevels.resize(static_cast<int>(mipLevelCount));
    for (size_t i = 0; i < mipLevelCount; ++i) {
        int idx = static_cast<int>(i);
        source.fLevels[idx].fPixels = SkTAddOffset<const void>(data, levelBuf[idx].offset);
        source.fLevels[idx].fRowBytes = levelBuf[idx].row_bytes;
    }
    source.fDstRect = SkIRect::MakeSize(dimensions);
    source.fXferFn = xferFn;
    return source;
}

bool UploadSource::attemptUploadOnhost() const {
    SkASSERT(this->isValid());
    const bool inst = fView.proxy()->isInstantiated();
    return skia_rs_graphite_tasks_upload_can_attempt_on_host(
                   fXferFn->isIdentity(), inst, inst && fView.proxy()->texture()->canUploadOnHost(),
                   fView.proxy()->unique()) &&
           fView.proxy()->texture()->uploadDataOnHost(*this);
}

UploadInstance::UploadInstance() = default;
UploadInstance::UploadInstance(UploadInstance&&) = default;
UploadInstance& UploadInstance::operator=(UploadInstance&&) = default;
UploadInstance::~UploadInstance() = default;
UploadInstance::UploadInstance(const Buffer* buffer, sk_sp<TextureProxy> textureProxy,
                               std::unique_ptr<ConditionalUploadContext> condContext)
        : fBuffer(buffer), fTextureProxy(textureProxy), fConditionalContext(std::move(condContext)) {}

UploadInstance UploadInstance::Make(Recorder* recorder, const UploadSource& source,
                                    std::unique_ptr<ConditionalUploadContext> condContext) {
    sk_sp<TextureProxy> textureProxy = source.view().refProxy();
    const SkIRect dstRect = source.dstRect();
    const SkTextureCompressionType compression = TextureFormatCompressionType(textureProxy->format());
    const Caps* caps = recorder->priv().caps();
    SkSpan<const MipLevel> levels = source.levels();
    uint32_t mipLevelCount = static_cast<uint32_t>(levels.size());

    skia_private::STArray<16, std::pair<size_t, size_t>> levelOffsetsAndRowBytes(mipLevelCount);
    auto [combinedBufferSize, minAlignment] = compute_combined_buffer_size(
            caps, textureProxy->format(), mipLevelCount, dstRect.size(), &levelOffsetsAndRowBytes);
    if (combinedBufferSize == 0) { return Invalid(); }

    auto [writer, bufferInfo] =
            recorder->priv().uploadBufferManager()->getTextureUploadWriter(combinedBufferSize, minAlignment);
    if (!bufferInfo.fBuffer) {
        SKIA_LOG_W("Failed to get write-mapped buffer for texture upload of size %zu", combinedBufferSize);
        return Invalid();
    }

    ATRACE_ANDROID_FRAMEWORK("Upload %s %sTexture [%dx%d]", TextureFormatName(textureProxy->format()),
                             mipLevelCount > 1 ? "MipMap " : "", dstRect.width(), dstRect.height());

    UploadInstance upload{bufferInfo.fBuffer, std::move(textureProxy), std::move(condContext)};
    skia_private::STArray<16, FfiLevelOffsetRowBytes> rsLevels;
    rsLevels.reserve_exact(levelOffsetsAndRowBytes.size());
    for (const auto& [off, rb] : levelOffsetsAndRowBytes) { rsLevels.push_back({off, rb}); }

    skia_private::STArray<16, FfiPlannedMipCopy> planned;
    planned.resize(static_cast<int>(mipLevelCount));
    skia_rs_graphite_tasks_upload_plan_mip_copies(
            to_rs(dstRect), static_cast<int32_t>(compression),
            caps->fullCompressedUploadSizeMustAlignToBlockDims(), bufferInfo.fOffset,
            rsLevels.data(), static_cast<size_t>(rsLevels.size()),
            planned.data(), static_cast<size_t>(planned.size()));

    for (uint32_t lvl = 0; lvl < mipLevelCount; lvl++) {
        const FfiPlannedMipCopy& copy = planned[static_cast<int>(lvl)];
        const auto [dstMipOffset, dstRowBytes] = levelOffsetsAndRowBytes[lvl];
        writer.convert(dstMipOffset, copy.block_dims.width, copy.block_dims.height,
                       levels[lvl].fPixels, levels[lvl].fRowBytes, source.formatXferFn(), dstRowBytes);
        SkASSERT((dstRect.left() == 0 && dstRect.top() == 0) ||
                 (mipLevelCount == 1 && compression == SkTextureCompressionType::kNone));
        upload.fCopyData.push_back({copy.buffer_offset, copy.buffer_row_bytes, from_rs(copy.dst_rect), copy.mip_level});
    }
    return upload;
}

bool UploadInstance::prepareResources(ResourceProvider* rp) {
    if (!TextureProxy::InstantiateIfNotLazy(rp, fTextureProxy.get())) {
        SKIA_LOG_E("Could not instantiate texture proxy for UploadTask!");
        return false;
    }
    return true;
}

Task::Status UploadInstance::addCommand(Context* ctx, CommandBuffer* cb, Task::ReplayTargetData replayData) const {
    using Status = Task::Status;
    SkASSERT(fTextureProxy && fTextureProxy->isInstantiated());
    if (fConditionalContext && !fConditionalContext->needsUpload(ctx)) { return Status::kSuccess; }

    if (fTextureProxy->texture() != replayData.fTarget) {
        if (!cb->copyBufferToTexture(fBuffer, fTextureProxy->refTexture(), fCopyData.data(), fCopyData.size())) {
            return Status::kFail;
        }
    } else {
        SkASSERT(fCopyData.size() == 1);
        const BufferTextureCopyData& copyData = fCopyData[0];
        FfiTransformedReplayCopy t = skia_rs_graphite_tasks_upload_transform_replay_copy(
                to_rs(copyData.fRect), copyData.fBufferOffset, copyData.fBufferRowBytes,
                TextureFormatBytesPerBlock(fTextureProxy->format()),
                to_rs(replayData.fTranslation), to_rs(replayData.fClip), to_rs(fTextureProxy->dimensions()));
        if (!t.has_intersection) { return Status::kSuccess; }
        BufferTextureCopyData transformedCopy = copyData;
        transformedCopy.fBufferOffset = t.buffer_offset;
        transformedCopy.fRect = from_rs(t.rect);
        if (!cb->copyBufferToTexture(fBuffer, fTextureProxy->refTexture(), &transformedCopy, 1)) {
            return Status::kFail;
        }
    }
    return (!fConditionalContext || fConditionalContext->uploadSubmitted()) ? Status::kSuccess : Status::kDiscard;
}

bool UploadList::recordUpload(Recorder* recorder, const UploadSource& source,
                              std::unique_ptr<ConditionalUploadContext> condContext) {
    UploadInstance instance = UploadInstance::Make(recorder, source, std::move(condContext));
    if (!instance.isValid()) { return false; }
    fInstances.emplace_back(std::move(instance));
    return true;
}

sk_sp<UploadTask> UploadTask::Make(UploadList* uploadList) {
    SkASSERT(uploadList);
    return uploadList->size() ? sk_sp<UploadTask>(new UploadTask(std::move(uploadList->fInstances))) : nullptr;
}
sk_sp<UploadTask> UploadTask::Make(UploadInstance instance) {
    return instance.isValid() ? sk_sp<UploadTask>(new UploadTask(std::move(instance))) : nullptr;
}
UploadTask::UploadTask(skia_private::TArray<UploadInstance>&& instances) : fInstances(std::move(instances)) {}
UploadTask::UploadTask(UploadInstance instance) { fInstances.emplace_back(std::move(instance)); }
UploadTask::~UploadTask() = default;

Task::Status UploadTask::prepareResources(ResourceProvider* rp, ScratchResourceManager*,
                                          sk_sp<const RuntimeEffectDictionary>) {
    for (auto& inst : fInstances) {
        SkASSERT(inst.isValid());
        if (!inst.prepareResources(rp)) { return Status::kFail; }
    }
    return Status::kSuccess;
}

Task::Status UploadTask::addCommands(Context* ctx, CommandBuffer* cb, ReplayTargetData rd) {
    size_t discardCount = 0;
    for (auto& inst : fInstances) {
        if (!inst.isValid()) { discardCount++; continue; }
        Status status = inst.addCommand(ctx, cb, rd);
        if (status == Status::kFail) {
            return static_cast<Status>(skia_rs_graphite_tasks_task_list_finish(
                    static_cast<size_t>(fInstances.size()), discardCount, true));
        }
        if (status == Status::kDiscard) { inst = UploadInstance::Invalid(); discardCount++; }
    }
    return static_cast<Status>(skia_rs_graphite_tasks_task_list_finish(
            static_cast<size_t>(fInstances.size()), discardCount, false));
}

}  // namespace skgpu::graphite
