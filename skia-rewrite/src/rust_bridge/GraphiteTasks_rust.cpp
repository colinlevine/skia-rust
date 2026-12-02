/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.23 (`skia-rs-graphite-tasks`),
// covering all 8 Graphite task files:
//   - src/gpu/graphite/task/ClearBuffersTask.cpp
//   - src/gpu/graphite/task/ComputeTask.cpp
//   - src/gpu/graphite/task/CopyTask.cpp
//   - src/gpu/graphite/task/DrawTask.cpp
//   - src/gpu/graphite/task/RenderPassTask.cpp
//   - src/gpu/graphite/task/SynchronizeToCpuTask.cpp
//   - src/gpu/graphite/task/TaskList.cpp
//   - src/gpu/graphite/task/UploadTask.cpp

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

#include <cstdint>
#include <utility>
#include <vector>

namespace {

struct RsIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct RsIPoint {
    int32_t x;
    int32_t y;
};

struct RsISize {
    int32_t width;
    int32_t height;
};

struct RsComputeTaskStep {
    bool is_child_task;
    size_t index_or_start;
    size_t count;
};

struct RsDrawTaskPrepareDecision {
    bool mark_resource_in_use;
    bool discard_already_prepared;
};

struct RsRenderPassTaskAddCommandsPlan {
    RsIPoint replay_translation;
    RsIRect replay_clip;
    RsISize msaa_size;
    RsIPoint resolve_offset;
    RsIRect render_target_bounds;
    RsIPoint adjusted_replay_translation;
};

struct RsLevelOffsetRowBytes {
    size_t offset;
    size_t row_bytes;
};

struct RsPlannedMipCopy {
    RsISize block_dims;
    size_t buffer_offset;
    size_t buffer_row_bytes;
    RsIRect dst_rect;
    uint32_t mip_level;
};

struct RsTransformedReplayCopy {
    bool has_intersection;
    size_t buffer_offset;
    RsIRect rect;
};

static_assert(static_cast<uint32_t>(skgpu::graphite::Task::Status::kSuccess) == 0);
static_assert(static_cast<uint32_t>(skgpu::graphite::Task::Status::kDiscard) == 1);
static_assert(static_cast<uint32_t>(skgpu::graphite::Task::Status::kFail) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kExact) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kApprox) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kMSAARenderArea) == 2);

extern "C" {
uint32_t skia_rs_graphite_tasks_clear_buffers_status(bool all_succeeded);
uint32_t skia_rs_graphite_tasks_sync_to_cpu_status(bool ok);
size_t skia_rs_graphite_tasks_compute_task_plan_steps(const bool* has_child_task,
                                                      size_t group_count,
                                                      RsComputeTaskStep* out_steps,
                                                      size_t out_cap);
bool skia_rs_graphite_tasks_copy_t2t_validate(bool has_src,
                                              bool has_dst,
                                              uint8_t src_format,
                                              uint8_t dst_format);
bool skia_rs_graphite_tasks_copy_b2b_validate_bounds(size_t src_size,
                                                     size_t src_offset,
                                                     size_t dst_size,
                                                     size_t dst_offset,
                                                     size_t copy_size);
void skia_rs_graphite_tasks_draw_task_prepare_decision(int32_t pending_read_count,
                                                       bool already_prepared,
                                                       RsDrawTaskPrepareDecision* out);
void skia_rs_graphite_tasks_render_pass_task_plan_add_commands(
        bool target_is_replay_target,
        RsIPoint replay_translation_in,
        RsIRect replay_clip_in,
        RsISize target_size,
        RsIRect draw_bounds,
        bool has_resolve_attachment,
        uint8_t color_load_op,
        uint8_t policy,
        RsRenderPassTaskAddCommandsPlan* out_plan);
RsISize skia_rs_graphite_tasks_render_pass_task_depth_dims(RsISize base_dims, uint8_t policy);
uint32_t skia_rs_graphite_tasks_task_list_finish(size_t total_count,
                                                 size_t discard_count,
                                                 bool failed);
int32_t skia_rs_graphite_tasks_task_list_find_last_non_null(const bool* present, size_t count);

void skia_rs_graphite_tasks_upload_compute_combined_buffer_size(
        size_t required_transfer_buffer_alignment,
        size_t texture_data_row_bytes_alignment,
        size_t bytes_per_block,
        int32_t compression_type,
        size_t mip_level_count,
        RsISize base_dimensions,
        RsLevelOffsetRowBytes* out_levels,
        size_t out_levels_cap,
        size_t* out_levels_len,
        size_t* out_combined_size,
        size_t* out_min_alignment);
bool skia_rs_graphite_tasks_upload_validate_source(RsIRect dst_rect,
                                                   bool dst_is_fully_lazy,
                                                   RsISize dst_dimensions,
                                                   bool dst_mipmapped,
                                                   size_t mip_level_count);
bool skia_rs_graphite_tasks_upload_plan_compressed_levels(int32_t compression_type,
                                                          RsISize dimensions,
                                                          bool mipmapped,
                                                          size_t data_size,
                                                          RsLevelOffsetRowBytes* out_levels,
                                                          size_t out_levels_cap,
                                                          size_t* out_levels_len);
bool skia_rs_graphite_tasks_upload_can_attempt_on_host(bool xfer_is_identity,
                                                       bool is_instantiated,
                                                       bool texture_can_upload_on_host,
                                                       bool proxy_is_unique);
size_t skia_rs_graphite_tasks_upload_plan_mip_copies(RsIRect dst_rect,
                                                     int32_t compression_type,
                                                     bool align_compressed_to_block_dims,
                                                     size_t base_buffer_offset,
                                                     const RsLevelOffsetRowBytes* levels,
                                                     size_t level_count,
                                                     RsPlannedMipCopy* out_copies,
                                                     size_t out_copies_cap);
void skia_rs_graphite_tasks_upload_transform_replay_copy(RsIRect orig_rect,
                                                         size_t orig_buffer_offset,
                                                         size_t buffer_row_bytes,
                                                         size_t bytes_per_block,
                                                         RsIPoint replay_translation,
                                                         RsIRect replay_clip,
                                                         RsISize texture_dimensions,
                                                         RsTransformedReplayCopy* out);
uint32_t skia_rs_graphite_tasks_status_from_bool(bool ok);
}  // extern "C"

inline RsIRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkIRect from_rs(const RsIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}
inline RsIPoint to_rs(const SkIPoint& p) { return {p.fX, p.fY}; }
inline SkIPoint from_rs(const RsIPoint& p) { return {p.x, p.y}; }
inline RsISize to_rs(const SkISize& s) { return {s.fWidth, s.fHeight}; }
inline SkISize from_rs(const RsISize& s) { return {s.width, s.height}; }

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// ClearBuffersTask (`src/gpu/graphite/task/ClearBuffersTask.cpp`)
// ============================================================================

sk_sp<ClearBuffersTask> ClearBuffersTask::Make(skia_private::TArray<BindBufferInfo> clearList) {
    return sk_sp<ClearBuffersTask>(new ClearBuffersTask(std::move(clearList)));
}

ClearBuffersTask::~ClearBuffersTask() {}

Task::Status ClearBuffersTask::addCommands(Context*,
                                           CommandBuffer* commandBuffer,
                                           ReplayTargetData) {
    bool result = true;
    for (const auto& c : fClearList) {
        result &= commandBuffer->clearBuffer(c.fBuffer, c.fOffset, c.fSize);
    }
    return static_cast<Status>(skia_rs_graphite_tasks_clear_buffers_status(result));
}

// ============================================================================
// ComputeTask (`src/gpu/graphite/task/ComputeTask.cpp`)
// ============================================================================

sk_sp<ComputeTask> ComputeTask::Make(DispatchGroupList dispatchGroups) {
    return sk_sp<ComputeTask>(new ComputeTask(std::move(dispatchGroups)));
}

ComputeTask::ComputeTask(DispatchGroupList dispatchGroups)
        : fDispatchGroups(std::move(dispatchGroups)), fChildTasks(fDispatchGroups.size()) {
    for (auto& group : fDispatchGroups) {
        fChildTasks.push_back(group->snapChildTask());
    }
}

ComputeTask::~ComputeTask() = default;

Task::Status ComputeTask::prepareResources(ResourceProvider* provider,
                                           ScratchResourceManager* scratchManager,
                                           sk_sp<const RuntimeEffectDictionary> rtd) {
    for (auto& child : fChildTasks) {
        if (child) {
            Status status = child->prepareResources(provider, scratchManager, rtd);
            if (status == Status::kFail) {
                return Status::kFail;
            } else if (status == Status::kDiscard) {
                child.reset();
            }
        }
    }
    for (const auto& group : fDispatchGroups) {
        if (!group->prepareResources(provider)) {
            return Status::kFail;
        }
    }
    return Status::kSuccess;
}

Task::Status ComputeTask::addCommands(Context* ctx,
                                      CommandBuffer* commandBuffer,
                                      ReplayTargetData rtd) {
    if (fDispatchGroups.empty()) {
        return Status::kDiscard;
    }
    SkASSERT(fDispatchGroups.size() == fChildTasks.size());

    const size_t groupCount = static_cast<size_t>(fDispatchGroups.size());
    skia_private::STArray<8, bool> hasChild;
    hasChild.reserve_exact(groupCount);
    for (int i = 0; i < fChildTasks.size(); ++i) {
        hasChild.push_back(fChildTasks[i] != nullptr);
    }

    size_t stepCount = skia_rs_graphite_tasks_compute_task_plan_steps(
            hasChild.data(), groupCount, nullptr, 0);
    std::vector<RsComputeTaskStep> steps(stepCount);
    skia_rs_graphite_tasks_compute_task_plan_steps(
            hasChild.data(), groupCount, steps.data(), steps.size());

    for (const RsComputeTaskStep& step : steps) {
        if (step.is_child_task) {
            Task* child = fChildTasks[static_cast<int>(step.index_or_start)].get();
            Status status = child->addCommands(ctx, commandBuffer, rtd);
            if (status == Status::kFail) {
                return Status::kFail;
            } else if (status == Status::kDiscard) {
                fChildTasks[static_cast<int>(step.index_or_start)].reset();
            }
        } else {
            const std::unique_ptr<DispatchGroup>* ptr =
                    &fDispatchGroups[static_cast<int>(step.index_or_start)];
            if (!commandBuffer->addComputePass({ptr, step.count})) {
                return Status::kFail;
            }
        }
    }
    return Status::kSuccess;
}

// ============================================================================
// CopyTask (`src/gpu/graphite/task/CopyTask.cpp`)
// ============================================================================

sk_sp<CopyBufferToBufferTask> CopyBufferToBufferTask::Make(const Buffer* srcBuffer,
                                                           size_t srcOffset,
                                                           sk_sp<Buffer> dstBuffer,
                                                           size_t dstOffset,
                                                           size_t size) {
    SkASSERT(srcBuffer);
    SkASSERT(dstBuffer);
    SkASSERT(skia_rs_graphite_tasks_copy_b2b_validate_bounds(
            srcBuffer->size(), srcOffset, dstBuffer->size(), dstOffset, size));
    return sk_sp<CopyBufferToBufferTask>(new CopyBufferToBufferTask(
            srcBuffer, srcOffset, std::move(dstBuffer), dstOffset, size));
}

CopyBufferToBufferTask::CopyBufferToBufferTask(const Buffer* srcBuffer,
                                               size_t srcOffset,
                                               sk_sp<Buffer> dstBuffer,
                                               size_t dstOffset,
                                               size_t size)
        : fSrcBuffer(srcBuffer)
        , fSrcOffset(srcOffset)
        , fDstBuffer(std::move(dstBuffer))
        , fDstOffset(dstOffset)
        , fSize(size) {}

CopyBufferToBufferTask::~CopyBufferToBufferTask() = default;

Task::Status CopyBufferToBufferTask::prepareResources(ResourceProvider*,
                                                      ScratchResourceManager*,
                                                      sk_sp<const RuntimeEffectDictionary>) {
    return Status::kSuccess;
}

Task::Status CopyBufferToBufferTask::addCommands(Context*,
                                                 CommandBuffer* commandBuffer,
                                                 ReplayTargetData) {
    return static_cast<Status>(skia_rs_graphite_tasks_status_from_bool(
            commandBuffer->copyBufferToBuffer(fSrcBuffer, fSrcOffset, fDstBuffer, fDstOffset,
                                              fSize)));
}

sk_sp<CopyTextureToBufferTask> CopyTextureToBufferTask::Make(sk_sp<TextureProxy> textureProxy,
                                                             SkIRect srcRect,
                                                             sk_sp<Buffer> buffer,
                                                             size_t bufferOffset,
                                                             size_t bufferRowBytes) {
    if (!textureProxy) {
        return nullptr;
    }
    return sk_sp<CopyTextureToBufferTask>(new CopyTextureToBufferTask(
            std::move(textureProxy), srcRect, std::move(buffer), bufferOffset, bufferRowBytes));
}

CopyTextureToBufferTask::CopyTextureToBufferTask(sk_sp<TextureProxy> textureProxy,
                                                 SkIRect srcRect,
                                                 sk_sp<Buffer> buffer,
                                                 size_t bufferOffset,
                                                 size_t bufferRowBytes)
        : fTextureProxy(std::move(textureProxy))
        , fSrcRect(srcRect)
        , fBuffer(std::move(buffer))
        , fBufferOffset(bufferOffset)
        , fBufferRowBytes(bufferRowBytes) {}

CopyTextureToBufferTask::~CopyTextureToBufferTask() {}

Task::Status CopyTextureToBufferTask::prepareResources(ResourceProvider*,
                                                       ScratchResourceManager*,
                                                       sk_sp<const RuntimeEffectDictionary>) {
    SkASSERT(fTextureProxy->isInstantiated() || fTextureProxy->isLazy());
    return Status::kSuccess;
}

Task::Status CopyTextureToBufferTask::addCommands(Context*,
                                                  CommandBuffer* commandBuffer,
                                                  ReplayTargetData) {
    return static_cast<Status>(skia_rs_graphite_tasks_status_from_bool(
            commandBuffer->copyTextureToBuffer(fTextureProxy->refTexture(),
                                               fSrcRect,
                                               std::move(fBuffer),
                                               fBufferOffset,
                                               fBufferRowBytes)));
}

sk_sp<CopyTextureToTextureTask> CopyTextureToTextureTask::Make(sk_sp<TextureProxy> srcProxy,
                                                               SkIRect srcRect,
                                                               sk_sp<TextureProxy> dstProxy,
                                                               SkIPoint dstPoint,
                                                               int dstLevel) {
    if (!srcProxy || !dstProxy) {
        return nullptr;
    }
    TextureFormat srcFormat = srcProxy->format();
    TextureFormat dstFormat = dstProxy->format();
    if (!skia_rs_graphite_tasks_copy_t2t_validate(true,
                                                  true,
                                                  static_cast<uint8_t>(srcFormat),
                                                  static_cast<uint8_t>(dstFormat))) {
        SKIA_LOG_E("Unable to copy between textures of different formats, src = %s, dst = %s",
                   TextureFormatName(srcFormat), TextureFormatName(dstFormat));
        return nullptr;
    }
    return sk_sp<CopyTextureToTextureTask>(new CopyTextureToTextureTask(
            std::move(srcProxy), srcRect, std::move(dstProxy), dstPoint, dstLevel));
}

CopyTextureToTextureTask::CopyTextureToTextureTask(sk_sp<TextureProxy> srcProxy,
                                                   SkIRect srcRect,
                                                   sk_sp<TextureProxy> dstProxy,
                                                   SkIPoint dstPoint,
                                                   int dstLevel)
        : fSrcProxy(std::move(srcProxy))
        , fSrcRect(srcRect)
        , fDstProxy(std::move(dstProxy))
        , fDstPoint(dstPoint)
        , fDstLevel(dstLevel) {}

CopyTextureToTextureTask::~CopyTextureToTextureTask() {}

Task::Status CopyTextureToTextureTask::prepareResources(ResourceProvider* resourceProvider,
                                                        ScratchResourceManager*,
                                                        sk_sp<const RuntimeEffectDictionary>) {
    if (!TextureProxy::InstantiateIfNotLazy(resourceProvider, fDstProxy.get())) {
        SKIA_LOG_E("Could not instantiate dst texture proxy for CopyTextureToTextureTask!");
        return Status::kFail;
    }
    return Status::kSuccess;
}

Task::Status CopyTextureToTextureTask::addCommands(Context*,
                                                   CommandBuffer* commandBuffer,
                                                   ReplayTargetData) {
    SkASSERT(fSrcProxy->isInstantiated());
    return static_cast<Status>(skia_rs_graphite_tasks_status_from_bool(
            commandBuffer->copyTextureToTexture(fSrcProxy->refTexture(),
                                                fSrcRect,
                                                fDstProxy->refTexture(),
                                                fDstPoint,
                                                fDstLevel)));
}

// ============================================================================
// DrawTask (`src/gpu/graphite/task/DrawTask.cpp`)
// ============================================================================

DrawTask::DrawTask(sk_sp<TextureProxy> target) : fTarget(std::move(target)) {}

DrawTask::~DrawTask() = default;

Task::Status DrawTask::prepareResources(ResourceProvider* resourceProvider,
                                        ScratchResourceManager* scratchManager,
                                        sk_sp<const RuntimeEffectDictionary> rteDict) {
    const int pendingReadCount = scratchManager->pendingReadCount(fTarget.get());
    RsDrawTaskPrepareDecision decision;
    skia_rs_graphite_tasks_draw_task_prepare_decision(pendingReadCount, fPrepared, &decision);

    if (decision.mark_resource_in_use) {
        SkASSERT(!fTarget->isLazy());
        scratchManager->markResourceInUse(this);
        if (decision.discard_already_prepared) {
            SkASSERT(fTarget->isInstantiated());
            return Status::kDiscard;
        }
    } else {
        SkASSERT(!fPrepared);
    }

    fPrepared = true;
    return fChildTasks.prepareResources(resourceProvider, scratchManager, rteDict);
}

void DrawTask::onUseCompleted(ScratchResourceManager* scratchManager) {
    SkASSERT(!fTarget->isLazy() && fTarget->isInstantiated());
    SkASSERT(scratchManager->pendingReadCount(fTarget.get()) > 0);
    if (scratchManager->removePendingRead(fTarget.get())) {
        scratchManager->returnTexture(fTarget->refTexture());
    }
}

Task::Status DrawTask::addCommands(Context* ctx,
                                   CommandBuffer* commandBuffer,
                                   ReplayTargetData replayTarget) {
    SkASSERT(fTarget->isInstantiated());
    return fChildTasks.addCommands(ctx, commandBuffer, replayTarget);
}

// ============================================================================
// RenderPassTask (`src/gpu/graphite/task/RenderPassTask.cpp`)
// ============================================================================

sk_sp<RenderPassTask> RenderPassTask::Make(DrawPassList passes,
                                           const RenderPassDesc& desc,
                                           sk_sp<TextureProxy> target,
                                           sk_sp<TextureProxy> dstCopy,
                                           SkIRect dstReadBounds) {
    SkASSERT(passes.size() == 1);
    SkASSERT(!dstCopy || (dstCopy->dimensions().width() >= dstReadBounds.width() &&
                          dstCopy->dimensions().height() >= dstReadBounds.height()));
    if (!target) {
        return nullptr;
    }

    if (desc.fColorResolveAttachment.fFormat != TextureFormat::kUnsupported) {
        SkASSERT(desc.fColorResolveAttachment.isCompatible(target->textureInfo()));
        SkASSERT(desc.fColorResolveAttachment.fSampleCount == SampleCount::k1);
        SkASSERT(!TextureFormatIsDepthOrStencil(desc.fColorResolveAttachment.fFormat));
        SkASSERT(desc.fColorAttachment.fFormat == desc.fColorResolveAttachment.fFormat);
        SkASSERT(desc.fColorAttachment.fSampleCount > SampleCount::k1);
        SkASSERT(desc.fSampleCount == desc.fColorAttachment.fSampleCount);
    } else {
        SkASSERT(desc.fColorAttachment.isCompatible(target->textureInfo()));
        SkASSERT(desc.fColorAttachment.fSampleCount == desc.fSampleCount ||
                 (desc.fColorAttachment.fSampleCount == SampleCount::k1 &&
                  desc.fSampleCount > SampleCount::k1));
    }

    if (desc.fDepthStencilAttachment.fFormat != TextureFormat::kUnsupported) {
        SkASSERT(TextureFormatIsDepthOrStencil(desc.fDepthStencilAttachment.fFormat));
        SkASSERT(desc.fDepthStencilAttachment.fSampleCount == desc.fSampleCount);
    }

    return sk_sp<RenderPassTask>(new RenderPassTask(
            std::move(passes), desc, std::move(target), std::move(dstCopy), dstReadBounds));
}

RenderPassTask::RenderPassTask(DrawPassList passes,
                               const RenderPassDesc& desc,
                               sk_sp<TextureProxy> target,
                               sk_sp<TextureProxy> dstCopy,
                               SkIRect dstReadBounds)
        : fDrawPasses(std::move(passes))
        , fRenderPassDesc(desc)
        , fTarget(std::move(target))
        , fDstCopy(std::move(dstCopy))
        , fDstReadBounds(dstReadBounds) {}

RenderPassTask::~RenderPassTask() = default;

Task::Status RenderPassTask::prepareResources(ResourceProvider* resourceProvider,
                                              ScratchResourceManager* scratchManager,
                                              sk_sp<const RuntimeEffectDictionary> runtimeDict) {
    SkASSERT(fTarget);
    SkASSERT(resourceProvider);

    bool instantiated;
    if (scratchManager->pendingReadCount(fTarget.get()) == 0) {
        instantiated = TextureProxy::InstantiateIfNotLazy(resourceProvider, fTarget.get());
    } else {
        instantiated = TextureProxy::InstantiateIfNotLazy(scratchManager, fTarget.get());
    }
    if (!instantiated) {
        SKIA_LOG_W("Failed to instantiate RenderPassTask target. Will not create renderpass!");
        SKIA_LOG_W("Dimensions are (%d, %d).",
                   fTarget->dimensions().width(), fTarget->dimensions().height());
        return Status::kFail;
    }

    SkASSERT(fDrawPasses.size() == 1);
    for (const auto& drawPass : fDrawPasses) {
        if (!drawPass->prepareResources(resourceProvider, runtimeDict, fRenderPassDesc)) {
            return Status::kFail;
        }
    }

    scratchManager->notifyResourcesConsumed();
    return Status::kSuccess;
}

Task::Status RenderPassTask::addCommands(Context* context,
                                         CommandBuffer* commandBuffer,
                                         ReplayTargetData replayData) {
    const Caps* caps = context->priv().caps();

    SkASSERT(fTarget && fTarget->isInstantiated());
    SkASSERT(!fDstCopy || fDstCopy->isInstantiated());
    SkASSERT(fDrawPasses.size() == 1);

    const bool hasResolve =
            fRenderPassDesc.fColorResolveAttachment.fFormat != TextureFormat::kUnsupported;

    RsRenderPassTaskAddCommandsPlan plan;
    skia_rs_graphite_tasks_render_pass_task_plan_add_commands(
            fTarget->texture() == replayData.fTarget,
            to_rs(replayData.fTranslation),
            to_rs(replayData.fClip),
            to_rs(fTarget->dimensions()),
            to_rs(fDrawPasses[0]->bounds()),
            hasResolve,
            static_cast<uint8_t>(fRenderPassDesc.fColorAttachment.fLoadOp),
            static_cast<uint8_t>(caps->attachmentSizePolicy()),
            &plan);

    ResourceProvider* resourceProvider = context->priv().resourceProvider();
    sk_sp<Texture> colorAttachment;
    sk_sp<Texture> resolveAttachment;
    if (hasResolve) {
        TextureInfo colorInfo = caps->getDefaultAttachmentTextureInfo(
                fRenderPassDesc.fColorAttachment, fTarget->isProtected(), Discardable::kYes);
        colorAttachment = resourceProvider->findOrCreateShareableTexture(
                from_rs(plan.msaa_size), colorInfo, "DiscardableMSAAAttachment");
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
        SkISize dimensions = from_rs(skia_rs_graphite_tasks_render_pass_task_depth_dims(
                to_rs(baseDims), static_cast<uint8_t>(caps->attachmentSizePolicy())));
        depthStencilAttachment = resourceProvider->findOrCreateShareableTexture(
                dimensions, dsInfo, "DepthStencilAttachment");
        if (!depthStencilAttachment) {
            SKIA_LOG_W("Could not get DepthStencil attachment for RenderPassTask");
            return Status::kFail;
        }
    }

    if (!commandBuffer->setReplayTranslationAndClip(
                from_rs(plan.adjusted_replay_translation),
                from_rs(plan.replay_clip),
                from_rs(plan.render_target_bounds))) {
        return Status::kSuccess;
    }

    return static_cast<Status>(skia_rs_graphite_tasks_status_from_bool(
            commandBuffer->addRenderPass(fRenderPassDesc,
                                         std::move(colorAttachment),
                                         std::move(resolveAttachment),
                                         std::move(depthStencilAttachment),
                                         fDstCopy ? fDstCopy->texture() : nullptr,
                                         fDstReadBounds,
                                         from_rs(plan.resolve_offset),
                                         fTarget->dimensions(),
                                         fDrawPasses)));
}

bool RenderPassTask::visitPipelines(const std::function<bool(const GraphicsPipeline*)>& visitor) {
    for (const std::unique_ptr<DrawPass>& pass : fDrawPasses) {
        for (const GraphicsPipelineHandle& pipelineHandle : pass->pipelineHandles()) {
            if (!visitor(pipelineHandle.pipelineOrNull().get())) {
                return false;
            }
        }
    }
    return true;
}

bool RenderPassTask::visitProxies(const std::function<bool(const TextureProxy*)>& visitor,
                                  bool readsOnly) {
    for (const std::unique_ptr<DrawPass>& pass : fDrawPasses) {
        for (const sk_sp<TextureProxy>& proxy : pass->sampledTextures()) {
            if (!visitor(proxy.get())) {
                return false;
            }
        }

        if (pass->storageFallbackTexture() && !visitor(pass->storageFallbackTexture())) {
            return false;
        }

        if (fDstCopy && !visitor(fDstCopy.get())) {
            return false;
        }

        if (!readsOnly && fTarget && !visitor(fTarget.get())) {
            return false;
        }
    }
    return true;
}

// ============================================================================
// SynchronizeToCpuTask (`src/gpu/graphite/task/SynchronizeToCpuTask.cpp`)
// ============================================================================

sk_sp<SynchronizeToCpuTask> SynchronizeToCpuTask::Make(sk_sp<Buffer> buffer) {
    return sk_sp<SynchronizeToCpuTask>(new SynchronizeToCpuTask(std::move(buffer)));
}

SynchronizeToCpuTask::~SynchronizeToCpuTask() {}

Task::Status SynchronizeToCpuTask::addCommands(Context*,
                                               CommandBuffer* commandBuffer,
                                               ReplayTargetData) {
    return static_cast<Status>(skia_rs_graphite_tasks_sync_to_cpu_status(
            commandBuffer->synchronizeBufferToCpu(std::move(fBuffer))));
}

// ============================================================================
// TaskList (`src/gpu/graphite/task/TaskList.cpp`)
// ============================================================================

using Status = Task::Status;

template <typename Fn>
Status TaskList::visitTasks(Fn fn) {
    size_t discardCount = 0;
    for (sk_sp<Task>& task : fTasks) {
        if (!task) {
            discardCount++;
            continue;
        }

        Status status = fn(task.get());
        if (status == Status::kFail) {
            return static_cast<Status>(skia_rs_graphite_tasks_task_list_finish(
                    static_cast<size_t>(fTasks.size()), discardCount, /*failed=*/true));
        } else if (status == Status::kDiscard) {
            task.reset();
            discardCount++;
        }
    }

    return static_cast<Status>(skia_rs_graphite_tasks_task_list_finish(
            static_cast<size_t>(fTasks.size()), discardCount, /*failed=*/false));
}

Status TaskList::prepareResources(ResourceProvider* resourceProvider,
                                  ScratchResourceManager* scratchManager,
                                  sk_sp<const RuntimeEffectDictionary> runtimeDict) {
    TRACE_EVENT1("skia.gpu", TRACE_FUNC, "# tasks", fTasks.size());
    scratchManager->pushScope();
    Status status = this->visitTasks([&](Task* task) {
        return task->prepareResources(resourceProvider, scratchManager, runtimeDict);
    });
    scratchManager->popScope();
    return status;
}

Status TaskList::addCommands(Context* context,
                             CommandBuffer* commandBuffer,
                             Task::ReplayTargetData replayData) {
    TRACE_EVENT1("skia.gpu", TRACE_FUNC, "# tasks", fTasks.size());
    return this->visitTasks([&](Task* task) {
        return task->addCommands(context, commandBuffer, replayData);
    });
}

bool TaskList::visitPipelines(const std::function<bool(const GraphicsPipeline*)>& visitor) {
    Status status = this->visitTasks([&](Task* task) {
        return task->visitPipelines(visitor) ? Status::kSuccess : Status::kFail;
    });
    return status != Status::kFail;
}

bool TaskList::visitProxies(const std::function<bool(const TextureProxy*)>& visitor,
                            bool readsOnly) {
    Status status = this->visitTasks([&](Task* task) {
        return task->visitProxies(visitor, readsOnly) ? Status::kSuccess : Status::kFail;
    });
    return status != Status::kFail;
}

#if defined(SK_DUMP_TASKS)
void TaskList::visit(const std::function<void(const Task* task, bool isLast)>& visitor) const {
    skia_private::STArray<16, bool> present;
    present.reserve_exact(fTasks.size());
    for (const sk_sp<Task>& task : fTasks) {
        present.push_back(task != nullptr);
    }
    int32_t lastIdx = skia_rs_graphite_tasks_task_list_find_last_non_null(
            present.data(), static_cast<size_t>(present.size()));
    const Task* lastNonNullTask = (lastIdx >= 0) ? fTasks[lastIdx].get() : nullptr;

    for (const sk_sp<Task>& task : fTasks) {
        if (task) {
            visitor(task.get(), task.get() == lastNonNullTask);
        }
    }
}
#endif

// ============================================================================
// UploadTask (`src/gpu/graphite/task/UploadTask.cpp`)
// ============================================================================

std::pair<size_t, size_t> compute_combined_buffer_size(
        const Caps* caps,
        TextureFormat format,
        int mipLevelCount,
        const SkISize& baseDimensions,
        skia_private::TArray<std::pair<size_t, size_t>>* levelOffsetsAndRowBytes) {
    SkASSERT(levelOffsetsAndRowBytes && levelOffsetsAndRowBytes->empty());
    SkASSERT(mipLevelCount >= 1);

    const size_t bytesPerBlock = TextureFormatBytesPerBlock(format);
    const SkTextureCompressionType compressionType = TextureFormatCompressionType(format);
    const size_t rowBytesAlign = caps->getAlignedTextureDataRowBytes(1, 1);

    std::vector<RsLevelOffsetRowBytes> levels(static_cast<size_t>(mipLevelCount));
    size_t outLen = 0;
    size_t combinedSize = 0;
    size_t minAlignment = 0;
    skia_rs_graphite_tasks_upload_compute_combined_buffer_size(
            caps->requiredTransferBufferAlignment(),
            rowBytesAlign,
            bytesPerBlock,
            static_cast<int32_t>(compressionType),
            static_cast<size_t>(mipLevelCount),
            to_rs(baseDimensions),
            levels.data(),
            levels.size(),
            &outLen,
            &combinedSize,
            &minAlignment);

    if (outLen == 0) {
        levelOffsetsAndRowBytes->clear();
        return {0, minAlignment};
    }

    for (size_t i = 0; i < outLen; ++i) {
        levelOffsetsAndRowBytes->push_back({levels[i].offset, levels[i].row_bytes});
    }
    SkASSERT(levelOffsetsAndRowBytes->size() == mipLevelCount);
    SkASSERT(combinedSize % minAlignment == 0);
    return {combinedSize, minAlignment};
}

UploadSource::UploadSource(TextureProxyView view) : fView(std::move(view)) {}
UploadSource::UploadSource(UploadSource&&) = default;
UploadSource& UploadSource::operator=(UploadSource&&) = default;
UploadSource::~UploadSource() = default;

UploadSource UploadSource::Make(const Caps* caps,
                                const TextureProxyView& dstView,
                                const SkColorInfo& srcColorInfo,
                                const SkColorInfo& dstColorInfo,
                                SkSpan<const MipLevel> levels,
                                const SkIRect& dstRect) {
    if (!skia_rs_graphite_tasks_upload_validate_source(
                to_rs(dstRect),
                dstView.proxy()->isFullyLazy(),
                to_rs(dstView.dimensions()),
                dstView.mipmapped() == Mipmapped::kYes,
                levels.size())) {
        return Invalid();
    }

    SkColorSpaceXformSteps csSteps{srcColorInfo.colorSpace(), srcColorInfo.alphaType(),
                                   dstColorInfo.colorSpace(), dstColorInfo.alphaType()};
    auto xferFn = TextureFormatXferFn::MakeCpuToGpu(srcColorInfo.colorType(),
                                                    csSteps,
                                                    dstView.proxy()->format(),
                                                    dstView.swizzle());
    if (!xferFn) {
        return Invalid();
    }

    UploadSource source{std::move(dstView)};
    for (size_t i = 0; i < levels.size(); ++i) {
        if (!levels[i].fPixels) {
            return Invalid();
        }
        source.fLevels.push_back(levels[i]);
    }

    source.fDstRect = dstRect;
    source.fXferFn = xferFn;
    return source;
}

UploadSource UploadSource::MakeCompressed(const Caps* caps,
                                          sk_sp<TextureProxy> textureProxy,
                                          const void* data,
                                          size_t dataSize) {
    if (!data) {
        return Invalid();
    }
    SkTextureCompressionType compression = TextureFormatCompressionType(textureProxy->format());
    const SkISize dimensions = textureProxy->dimensions();

    skia_private::STArray<16, RsLevelOffsetRowBytes> levelBuf;
    levelBuf.resize(32);
    size_t mipLevelCount = 0;
    if (!skia_rs_graphite_tasks_upload_plan_compressed_levels(
                static_cast<int32_t>(compression),
                to_rs(dimensions),
                textureProxy->mipmapped() == Mipmapped::kYes,
                dataSize,
                levelBuf.data(),
                static_cast<size_t>(levelBuf.size()),
                &mipLevelCount)) {
        return Invalid();
    }

    auto xferFn = TextureFormatXferFn::MakeIdentity(textureProxy->format());
    SkASSERT(xferFn.has_value());

    UploadSource source{TextureProxyView(textureProxy)};
    source.fLevels.resize(static_cast<int>(mipLevelCount));
    for (size_t i = 0; i < mipLevelCount; ++i) {
        source.fLevels[static_cast<int>(i)].fPixels =
                SkTAddOffset<const void>(data, levelBuf[static_cast<int>(i)].offset);
        source.fLevels[static_cast<int>(i)].fRowBytes = levelBuf[static_cast<int>(i)].row_bytes;
    }

    source.fDstRect = SkIRect::MakeSize(dimensions);
    source.fXferFn = xferFn;
    return source;
}

bool UploadSource::attemptUploadOnhost() const {
    SkASSERT(this->isValid());

    const bool isInstantiated = fView.proxy()->isInstantiated();
    const bool canHost = isInstantiated && fView.proxy()->texture()->canUploadOnHost();
    if (!skia_rs_graphite_tasks_upload_can_attempt_on_host(
                fXferFn->isIdentity(), isInstantiated, canHost, fView.proxy()->unique())) {
        return false;
    }
    return fView.proxy()->texture()->uploadDataOnHost(*this);
}

UploadInstance::UploadInstance() = default;
UploadInstance::UploadInstance(UploadInstance&&) = default;
UploadInstance& UploadInstance::operator=(UploadInstance&&) = default;
UploadInstance::~UploadInstance() = default;

UploadInstance::UploadInstance(const Buffer* buffer,
                               sk_sp<TextureProxy> textureProxy,
                               std::unique_ptr<ConditionalUploadContext> condContext)
        : fBuffer(buffer)
        , fTextureProxy(textureProxy)
        , fConditionalContext(std::move(condContext)) {}

UploadInstance UploadInstance::Make(Recorder* recorder,
                                    const UploadSource& source,
                                    std::unique_ptr<ConditionalUploadContext> condContext) {
    sk_sp<TextureProxy> textureProxy = source.view().refProxy();
    const SkIRect dstRect = source.dstRect();
    const SkTextureCompressionType compression =
            TextureFormatCompressionType(textureProxy->format());

    const Caps* caps = recorder->priv().caps();
    SkSpan<const MipLevel> levels = source.levels();
    uint32_t mipLevelCount = static_cast<uint32_t>(levels.size());

    skia_private::STArray<16, std::pair<size_t, size_t>> levelOffsetsAndRowBytes(mipLevelCount);
    auto [combinedBufferSize, minAlignment] = compute_combined_buffer_size(
            caps, textureProxy->format(), mipLevelCount, dstRect.size(), &levelOffsetsAndRowBytes);
    if (combinedBufferSize == 0) {
        return Invalid();
    }

    UploadBufferManager* bufferMgr = recorder->priv().uploadBufferManager();
    auto [writer, bufferInfo] = bufferMgr->getTextureUploadWriter(combinedBufferSize, minAlignment);

    if (!bufferInfo.fBuffer) {
        SKIA_LOG_W("Failed to get write-mapped buffer for texture upload of size %zu",
                   combinedBufferSize);
        return Invalid();
    }

    ATRACE_ANDROID_FRAMEWORK("Upload %s %sTexture [%dx%d]",
                             TextureFormatName(textureProxy->format()),
                             mipLevelCount > 1 ? "MipMap " : "",
                             dstRect.width(),
                             dstRect.height());

    UploadInstance upload{bufferInfo.fBuffer, std::move(textureProxy), std::move(condContext)};

    skia_private::STArray<16, RsLevelOffsetRowBytes> rsLevels;
    rsLevels.reserve_exact(levelOffsetsAndRowBytes.size());
    for (const auto& pair : levelOffsetsAndRowBytes) {
        rsLevels.push_back({pair.first, pair.second});
    }

    std::vector<RsPlannedMipCopy> planned(mipLevelCount);
    skia_rs_graphite_tasks_upload_plan_mip_copies(
            to_rs(dstRect),
            static_cast<int32_t>(compression),
            caps->fullCompressedUploadSizeMustAlignToBlockDims(),
            bufferInfo.fOffset,
            rsLevels.data(),
            static_cast<size_t>(rsLevels.size()),
            planned.data(),
            planned.size());

    for (uint32_t currentMipLevel = 0; currentMipLevel < mipLevelCount; currentMipLevel++) {
        const RsPlannedMipCopy& copy = planned[currentMipLevel];
        const size_t srcRowBytes = levels[currentMipLevel].fRowBytes;
        const auto [dstMipOffset, dstRowBytes] = levelOffsetsAndRowBytes[currentMipLevel];

        const void* src = levels[currentMipLevel].fPixels;
        writer.convert(dstMipOffset, copy.block_dims.width, copy.block_dims.height,
                       src, srcRowBytes, source.formatXferFn(), dstRowBytes);

        SkASSERT((dstRect.left() == 0 && dstRect.top() == 0) ||
                 (mipLevelCount == 1 && compression == SkTextureCompressionType::kNone));
        upload.fCopyData.push_back({
            copy.buffer_offset,
            copy.buffer_row_bytes,
            from_rs(copy.dst_rect),
            copy.mip_level,
        });
    }

    return upload;
}

bool UploadInstance::prepareResources(ResourceProvider* resourceProvider) {
    if (!TextureProxy::InstantiateIfNotLazy(resourceProvider, fTextureProxy.get())) {
        SKIA_LOG_E("Could not instantiate texture proxy for UploadTask!");
        return false;
    }
    return true;
}

Task::Status UploadInstance::addCommand(Context* context,
                                        CommandBuffer* commandBuffer,
                                        Task::ReplayTargetData replayData) const {
    using Status = Task::Status;
    SkASSERT(fTextureProxy && fTextureProxy->isInstantiated());

    if (fConditionalContext && !fConditionalContext->needsUpload(context)) {
        return Status::kSuccess;
    }

    if (fTextureProxy->texture() != replayData.fTarget) {
        if (!commandBuffer->copyBufferToTexture(fBuffer,
                                                fTextureProxy->refTexture(),
                                                fCopyData.data(),
                                                fCopyData.size())) {
            return Status::kFail;
        }
    } else {
        SkASSERT(fCopyData.size() == 1);
        const BufferTextureCopyData& copyData = fCopyData[0];
        const size_t bpp = TextureFormatBytesPerBlock(fTextureProxy->format());

        RsTransformedReplayCopy transformed;
        skia_rs_graphite_tasks_upload_transform_replay_copy(
                to_rs(copyData.fRect),
                copyData.fBufferOffset,
                copyData.fBufferRowBytes,
                bpp,
                to_rs(replayData.fTranslation),
                to_rs(replayData.fClip),
                to_rs(fTextureProxy->dimensions()),
                &transformed);

        if (!transformed.has_intersection) {
            return Status::kSuccess;
        }

        BufferTextureCopyData transformedCopyData = copyData;
        transformedCopyData.fBufferOffset = transformed.buffer_offset;
        transformedCopyData.fRect = from_rs(transformed.rect);

        if (!commandBuffer->copyBufferToTexture(fBuffer,
                                                fTextureProxy->refTexture(),
                                                &transformedCopyData, 1)) {
            return Status::kFail;
        }
    }

    if (!fConditionalContext || fConditionalContext->uploadSubmitted()) {
        return Status::kSuccess;
    } else {
        return Status::kDiscard;
    }
}

bool UploadList::recordUpload(Recorder* recorder,
                              const UploadSource& source,
                              std::unique_ptr<ConditionalUploadContext> condContext) {
    UploadInstance instance = UploadInstance::Make(recorder, source, std::move(condContext));
    if (!instance.isValid()) {
        return false;
    }

    fInstances.emplace_back(std::move(instance));
    return true;
}

sk_sp<UploadTask> UploadTask::Make(UploadList* uploadList) {
    SkASSERT(uploadList);
    if (!uploadList->size()) {
        return nullptr;
    }
    return sk_sp<UploadTask>(new UploadTask(std::move(uploadList->fInstances)));
}

sk_sp<UploadTask> UploadTask::Make(UploadInstance instance) {
    if (!instance.isValid()) {
        return nullptr;
    }
    return sk_sp<UploadTask>(new UploadTask(std::move(instance)));
}

UploadTask::UploadTask(skia_private::TArray<UploadInstance>&& instances)
        : fInstances(std::move(instances)) {}

UploadTask::UploadTask(UploadInstance instance) {
    fInstances.emplace_back(std::move(instance));
}

UploadTask::~UploadTask() {}

Task::Status UploadTask::prepareResources(ResourceProvider* resourceProvider,
                                          ScratchResourceManager*,
                                          sk_sp<const RuntimeEffectDictionary>) {
    for (int i = 0; i < fInstances.size(); ++i) {
        SkASSERT(fInstances[i].isValid());
        if (!fInstances[i].prepareResources(resourceProvider)) {
            return Status::kFail;
        }
    }
    return Status::kSuccess;
}

Task::Status UploadTask::addCommands(Context* context,
                                     CommandBuffer* commandBuffer,
                                     ReplayTargetData replayData) {
    size_t discardCount = 0;
    for (int i = 0; i < fInstances.size(); ++i) {
        if (!fInstances[i].isValid()) {
            discardCount++;
            continue;
        }
        Status status = fInstances[i].addCommand(context, commandBuffer, replayData);
        if (status == Status::kFail) {
            return static_cast<Status>(skia_rs_graphite_tasks_task_list_finish(
                    static_cast<size_t>(fInstances.size()), discardCount, /*failed=*/true));
        } else if (status == Status::kDiscard) {
            fInstances[i] = UploadInstance::Invalid();
            discardCount++;
        }
    }

    return static_cast<Status>(skia_rs_graphite_tasks_task_list_finish(
            static_cast<size_t>(fInstances.size()), discardCount, /*failed=*/false));
}

}  // namespace skgpu::graphite
