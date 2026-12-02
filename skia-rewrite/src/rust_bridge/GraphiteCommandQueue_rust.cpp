/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.23 (`skia-rs-graphite-tasks`),
// covering:
//   - src/gpu/graphite/RenderPassDesc.cpp
//   - src/gpu/graphite/CommandBuffer.cpp
//   - src/gpu/graphite/GpuWorkSubmission.cpp
//   - src/gpu/graphite/QueueManager.cpp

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

#if defined(SK_DEBUG)
#include "src/gpu/graphite/SharedContext.h"
#endif

#include <cstdint>
#include <string>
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

struct RsAttachmentDesc {
    uint8_t format;
    uint8_t load_op;
    uint8_t store_op;
    uint8_t sample_count;
};

struct RsRenderPassDesc {
    RsAttachmentDesc color_attachment;
    RsAttachmentDesc color_resolve_attachment;
    RsAttachmentDesc depth_stencil_attachment;
    uint16_t write_swizzle_key;
    uint8_t sample_count;
    uint8_t dst_read_strategy;
    float clear_color[4];
    float clear_depth;
    uint32_t clear_stencil;
};

struct RsRenderPassMakeParams {
    uint8_t color_format;
    uint8_t target_sample_count;
    uint8_t compatible_msaa_sample_count;
    bool msaa_render_to_single_sampled;
    bool avoid_depth_mode;
    uint8_t load_op;
    uint8_t store_op;
    uint8_t dst_read_strategy;
    uint32_t depth_stencil_flags;
    float clear_color[4];
    bool requires_msaa;
    uint16_t write_swizzle_key;
};

struct RsRenderPassPlan {
    bool skip_pass;
    RsIRect render_area_bounds;
    RsIRect dst_read_bounds;
    RsIRect viewport;
    int32_t total_commands;
};

struct RsGpuStats {
    uint64_t elapsed_time;
    uint64_t num_occlusion_pass_samples;
};

static_assert(sizeof(RsIRect) == sizeof(SkIRect));
static_assert(sizeof(RsIPoint) == sizeof(SkIPoint));
static_assert(sizeof(RsISize) == sizeof(SkISize));
static_assert(sizeof(RsAttachmentDesc) == sizeof(skgpu::graphite::AttachmentDesc));

static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kLoad) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kClear) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kDiscard) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::StoreOp::kStore) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::StoreOp::kDiscard) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kUnsupported) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kNoneRequired) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kTextureCopy) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kReadFromInput) == 3);

extern "C" {
bool skia_rs_graphite_tasks_attachment_is_compatible(RsAttachmentDesc desc,
                                                     uint8_t view_format,
                                                     uint8_t sample_count);
size_t skia_rs_graphite_tasks_attachment_to_string(RsAttachmentDesc desc,
                                                   const char* format_name,
                                                   uint8_t* out_buf,
                                                   size_t out_cap);
void skia_rs_graphite_tasks_render_pass_desc_make(
        const RsRenderPassMakeParams* params,
        uint8_t (*ds_format_cb)(void*, uint32_t),
        void* cb_ctx,
        RsRenderPassDesc* out_desc);
size_t skia_rs_graphite_tasks_render_pass_desc_to_string(const RsRenderPassDesc* desc,
                                                         const char* color_name,
                                                         const char* resolve_name,
                                                         const char* ds_name,
                                                         uint8_t* out_buf,
                                                         size_t out_cap);
size_t skia_rs_graphite_tasks_render_pass_desc_to_pipeline_label(const RsRenderPassDesc* desc,
                                                                 const char* color_name,
                                                                 const char* ds_name,
                                                                 uint8_t* out_buf,
                                                                 size_t out_cap);

bool skia_rs_graphite_tasks_cb_set_replay_translation_and_clip(RsIPoint translation,
                                                               RsIRect clip,
                                                               RsIRect render_target_bounds,
                                                               RsIRect* out_rt_bounds);
void skia_rs_graphite_tasks_cb_plan_render_pass(const RsIRect* draw_pass_bounds,
                                                const int32_t* draw_pass_cmd_counts,
                                                size_t draw_pass_count,
                                                uint8_t color_load_op,
                                                RsIRect render_target_bounds,
                                                RsIPoint replay_translation,
                                                RsIRect dst_read_bounds_in,
                                                bool has_dst_copy,
                                                RsISize dst_copy_dims,
                                                RsISize viewport_dims,
                                                RsRenderPassPlan* out_plan);
bool skia_rs_graphite_tasks_cb_validate_copy_t2t(bool src_protected, bool dst_protected);

bool skia_rs_graphite_tasks_submission_is_finished(bool backend_is_finished,
                                                   bool has_async_map_counter,
                                                   bool async_map_counter_unique);
bool skia_rs_graphite_tasks_submission_merge_gpu_stats(bool has_unprotected,
                                                       RsGpuStats unprotected_stats,
                                                       bool has_protected,
                                                       RsGpuStats protected_stats,
                                                       RsGpuStats* out_stats);
uint32_t skia_rs_graphite_tasks_submission_finished_proc_action(bool success, bool has_stats);

void skia_rs_graphite_tasks_qm_filter_gpu_stats_flags(uint32_t requested,
                                                      uint32_t supported,
                                                      uint32_t* out_active,
                                                      uint32_t* out_unsupported);
bool skia_rs_graphite_tasks_qm_check_recording_order(uint32_t recorder_id,
                                                     bool has_prev,
                                                     uint32_t prev_id,
                                                     uint32_t unique_id);
uint32_t skia_rs_graphite_tasks_qm_decide_submit(bool has_unprotected_cb,
                                                 bool has_protected_cb,
                                                 bool has_callback,
                                                 bool has_outstanding_submissions);
bool skia_rs_graphite_tasks_qm_has_pending_work(bool has_unprotected_cb, bool has_protected_cb);
}  // extern "C"

inline RsIRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkIRect from_rs(const RsIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}
inline RsIPoint to_rs(const SkIPoint& p) { return {p.fX, p.fY}; }
inline RsISize to_rs(const SkISize& s) { return {s.fWidth, s.fHeight}; }

inline RsAttachmentDesc to_rs(const skgpu::graphite::AttachmentDesc& a) {
    return {
        static_cast<uint8_t>(a.fFormat),
        static_cast<uint8_t>(a.fLoadOp),
        static_cast<uint8_t>(a.fStoreOp),
        static_cast<uint8_t>(a.fSampleCount),
    };
}

inline skgpu::graphite::AttachmentDesc from_rs(const RsAttachmentDesc& a) {
    return {
        static_cast<skgpu::graphite::TextureFormat>(a.format),
        static_cast<skgpu::graphite::LoadOp>(a.load_op),
        static_cast<skgpu::graphite::StoreOp>(a.store_op),
        static_cast<skgpu::graphite::SampleCount>(a.sample_count),
    };
}

inline RsRenderPassDesc to_rs(const skgpu::graphite::RenderPassDesc& d) {
    RsRenderPassDesc out;
    out.color_attachment = to_rs(d.fColorAttachment);
    out.color_resolve_attachment = to_rs(d.fColorResolveAttachment);
    out.depth_stencil_attachment = to_rs(d.fDepthStencilAttachment);
    out.write_swizzle_key = d.fWriteSwizzle.asKey();
    out.sample_count = static_cast<uint8_t>(d.fSampleCount);
    out.dst_read_strategy = static_cast<uint8_t>(d.fDstReadStrategy);
    for (int i = 0; i < 4; ++i) {
        out.clear_color[i] = d.fClearColor[i];
    }
    out.clear_depth = d.fClearDepth;
    out.clear_stencil = d.fClearStencil;
    return out;
}

inline skgpu::Swizzle swizzle_from_key(uint16_t key) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto ch = [](uint16_t idx) -> char { return idx < 6 ? kChars[idx] : 'r'; };
    return skgpu::Swizzle(ch((key >> 0) & 0xf),
                          ch((key >> 4) & 0xf),
                          ch((key >> 8) & 0xf),
                          ch((key >> 12) & 0xf));
}

inline skgpu::graphite::RenderPassDesc from_rs(const RsRenderPassDesc& d) {
    skgpu::graphite::RenderPassDesc out;
    out.fColorAttachment = from_rs(d.color_attachment);
    out.fColorResolveAttachment = from_rs(d.color_resolve_attachment);
    out.fDepthStencilAttachment = from_rs(d.depth_stencil_attachment);
    out.fWriteSwizzle = swizzle_from_key(d.write_swizzle_key);
    out.fSampleCount = static_cast<skgpu::graphite::SampleCount>(d.sample_count);
    out.fDstReadStrategy = static_cast<skgpu::graphite::DstReadStrategy>(d.dst_read_strategy);
    for (int i = 0; i < 4; ++i) {
        out.fClearColor[i] = d.clear_color[i];
    }
    out.fClearDepth = d.clear_depth;
    out.fClearStencil = d.clear_stencil;
    return out;
}

template <typename Fn>
SkString rs_to_skstring(Fn&& fn) {
    char stack_buf[256];
    size_t len = fn(reinterpret_cast<uint8_t*>(stack_buf), sizeof(stack_buf));
    if (len <= sizeof(stack_buf)) {
        return SkString(stack_buf, len);
    }
    SkString out(len);
    fn(reinterpret_cast<uint8_t*>(out.data()), len);
    return out;
}

uint8_t resolve_ds_format_cb(void* ctx, uint32_t flags) {
    const auto* caps = static_cast<const skgpu::graphite::Caps*>(ctx);
    auto dsFlags = static_cast<skgpu::graphite::DepthStencilFlags>(flags);
    return static_cast<uint8_t>(caps->getDepthStencilFormat(dsFlags));
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// RenderPassDesc (`src/gpu/graphite/RenderPassDesc.cpp`)
// ============================================================================

RenderPassDesc RenderPassDesc::Make(const Caps* caps,
                                    const TextureInfo& targetInfo,
                                    LoadOp loadOp,
                                    StoreOp storeOp,
                                    SkEnumBitMask<DepthStencilFlags> depthStencilFlags,
                                    const std::array<float, 4>& clearColor,
                                    bool requiresMSAA,
                                    Swizzle writeSwizzle,
                                    const DstReadStrategy dstReadStrategy) {
    SkASSERT(storeOp == StoreOp::kStore);

    RsRenderPassMakeParams params;
    params.color_format = static_cast<uint8_t>(TextureInfoPriv::ViewFormat(targetInfo));
    params.target_sample_count = static_cast<uint8_t>(targetInfo.sampleCount());
    params.compatible_msaa_sample_count =
            requiresMSAA ? static_cast<uint8_t>(caps->getCompatibleMSAASampleCount(targetInfo))
                         : params.target_sample_count;
    params.msaa_render_to_single_sampled = caps->isRenderableWithMSRTSS(targetInfo);
    params.avoid_depth_mode = caps->avoidDepthMode();
    params.load_op = static_cast<uint8_t>(loadOp);
    params.store_op = static_cast<uint8_t>(storeOp);
    params.dst_read_strategy = static_cast<uint8_t>(dstReadStrategy);
    params.depth_stencil_flags = static_cast<uint32_t>(depthStencilFlags.value());
    for (int i = 0; i < 4; ++i) {
        params.clear_color[i] = clearColor[i];
    }
    params.requires_msaa = requiresMSAA;
    params.write_swizzle_key = writeSwizzle.asKey();

    RsRenderPassDesc outDesc;
    skia_rs_graphite_tasks_render_pass_desc_make(
            &params, &resolve_ds_format_cb, const_cast<Caps*>(caps), &outDesc);
    return from_rs(outDesc);
}

SkString RenderPassDesc::toString() const {
    RsRenderPassDesc rs = to_rs(*this);
    const char* cName = TextureFormatName(fColorAttachment.fFormat);
    const char* rName = TextureFormatName(fColorResolveAttachment.fFormat);
    const char* dsName = TextureFormatName(fDepthStencilAttachment.fFormat);
    return rs_to_skstring([&](uint8_t* buf, size_t cap) {
        return skia_rs_graphite_tasks_render_pass_desc_to_string(
                &rs, cName, rName, dsName, buf, cap);
    });
}

SkString RenderPassDesc::toPipelineLabel() const {
    SkASSERT(fColorAttachment.fFormat != TextureFormat::kUnsupported);
    SkASSERT(fColorResolveAttachment.fFormat == TextureFormat::kUnsupported ||
             fColorResolveAttachment.fFormat == fColorAttachment.fFormat);
    SkASSERT(fColorResolveAttachment.fFormat == TextureFormat::kUnsupported ||
             fColorResolveAttachment.fSampleCount == SampleCount::k1);
    SkASSERT(fColorAttachment.fSampleCount == fSampleCount ||
             (fColorAttachment.fSampleCount == SampleCount::k1 && fSampleCount > SampleCount::k1));

    RsRenderPassDesc rs = to_rs(*this);
    const char* cName = TextureFormatName(fColorAttachment.fFormat);
    const char* dsName = (fDepthStencilAttachment.fFormat != TextureFormat::kUnsupported)
                                 ? TextureFormatName(fDepthStencilAttachment.fFormat)
                                 : "{}";
    return rs_to_skstring([&](uint8_t* buf, size_t cap) {
        return skia_rs_graphite_tasks_render_pass_desc_to_pipeline_label(
                &rs, cName, dsName, buf, cap);
    });
}

SkString AttachmentDesc::toString() const {
    RsAttachmentDesc rs = to_rs(*this);
    const char* name = (fFormat != TextureFormat::kUnsupported) ? TextureFormatName(fFormat) : "";
    return rs_to_skstring([&](uint8_t* buf, size_t cap) {
        return skia_rs_graphite_tasks_attachment_to_string(rs, name, buf, cap);
    });
}

bool AttachmentDesc::isCompatible(const TextureInfo& texInfo) const {
    return skia_rs_graphite_tasks_attachment_is_compatible(
            to_rs(*this),
            static_cast<uint8_t>(TextureInfoPriv::ViewFormat(texInfo)),
            static_cast<uint8_t>(texInfo.sampleCount()));
}

// ============================================================================
// CommandBuffer (`src/gpu/graphite/CommandBuffer.cpp`)
// ============================================================================

CommandBuffer::CommandBuffer(Protected isProtected) : fIsProtected(isProtected) {}

CommandBuffer::~CommandBuffer() {
    this->releaseResources();
}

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
    for (const gr_cb<Resource>& trackedResource : fCommandBufferResources) {
        if (trackedResource.get() == resource) {
            return true;
        }
    }
    const auto* globalCache = this->resourceProvider()->sharedContext()->globalCache();
    return globalCache->isResourceTracked(resource);
}
#endif

void CommandBuffer::addBuffersToAsyncMapOnSubmit(SkSpan<const sk_sp<Buffer>> buffers) {
    for (size_t i = 0; i < buffers.size(); ++i) {
        SkASSERT(buffers[i]);
        fBuffersToAsyncMap.push_back(buffers[i]);
    }
}

SkSpan<const sk_sp<Buffer>> CommandBuffer::buffersToAsyncMapOnSubmit() const {
    return fBuffersToAsyncMap;
}

bool CommandBuffer::addRenderPass(const RenderPassDesc& renderPassDesc,
                                  sk_sp<Texture> colorTexture,
                                  sk_sp<Texture> resolveTexture,
                                  sk_sp<Texture> depthStencilTexture,
                                  const Texture* dstCopy,
                                  SkIRect dstReadBounds,
                                  SkIPoint resolveOffset,
                                  SkISize viewportDims,
                                  const DrawPassList& drawPasses) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(!dstCopy || this->isResourceTracked(dstCopy));

    skia_private::STArray<4, RsIRect> passBounds;
    skia_private::STArray<4, int32_t> passCmdCounts;
    passBounds.reserve_exact(drawPasses.size());
    passCmdCounts.reserve_exact(drawPasses.size());
    for (const auto& drawPass : drawPasses) {
        passBounds.push_back(to_rs(drawPass->bounds()));
        passCmdCounts.push_back(drawPass->commandCount());
    }

    RsRenderPassPlan plan;
    skia_rs_graphite_tasks_cb_plan_render_pass(
            passBounds.data(),
            passCmdCounts.data(),
            static_cast<size_t>(drawPasses.size()),
            static_cast<uint8_t>(renderPassDesc.fColorAttachment.fLoadOp),
            to_rs(fRenderTargetBounds),
            to_rs(fReplayTranslation),
            to_rs(dstReadBounds),
            dstCopy != nullptr,
            dstCopy ? to_rs(dstCopy->dimensions()) : RsISize{0, 0},
            to_rs(viewportDims),
            &plan);

    fRenderAreaBounds = from_rs(plan.render_area_bounds);
    if (plan.skip_pass) {
        return true;
    }

    fDstCopy.first = dstCopy;
    fDstReadBounds = from_rs(plan.dst_read_bounds);
    if (dstCopy && !fDstCopy.second) {
        sk_sp<Sampler> nearestNeighbor = this->resourceProvider()->findOrCreateCompatibleSampler(
                {SkFilterMode::kNearest, SkTileMode::kClamp});
        fDstCopy.second = nearestNeighbor.get();
        this->trackResource(std::move(nearestNeighbor));
    }

    SkIRect viewport = from_rs(plan.viewport);
    if (!this->onAddRenderPass(renderPassDesc,
                               colorTexture.get(),
                               resolveTexture.get(),
                               depthStencilTexture.get(),
                               resolveOffset,
                               viewport,
                               drawPasses)) {
        return false;
    }

    if (colorTexture) {
        this->trackResource(std::move(colorTexture));
    }
    if (resolveTexture) {
        this->trackResource(std::move(resolveTexture));
    }
    if (depthStencilTexture) {
        this->trackResource(std::move(depthStencilTexture));
    }
    SkDEBUGCODE(fHasWork = true;)

    fNumPendingCommands += plan.total_commands;
    fNumPendingPasses++;

    return true;
}

bool CommandBuffer::addComputePass(DispatchGroupSpan dispatchGroups) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);

    if (!this->onAddComputePass(dispatchGroups)) {
        return false;
    }

    SkDEBUGCODE(fHasWork = true;)

    for (const auto& group : dispatchGroups) {
        fNumPendingCommands += group->dispatches().size();
    }
    fNumPendingPasses++;

    return true;
}

bool CommandBuffer::copyBufferToBuffer(const Buffer* srcBuffer,
                                       size_t srcOffset,
                                       sk_sp<Buffer> dstBuffer,
                                       size_t dstOffset,
                                       size_t size) {
    SkASSERT(srcBuffer);
    SkASSERT(this->isResourceTracked(srcBuffer));
    SkASSERT(dstBuffer);

    if (!this->onCopyBufferToBuffer(srcBuffer, srcOffset, dstBuffer.get(), dstOffset, size)) {
        return false;
    }

    this->trackResource(std::move(dstBuffer));
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::copyTextureToBuffer(sk_sp<Texture> texture,
                                        SkIRect srcRect,
                                        sk_sp<Buffer> buffer,
                                        size_t bufferOffset,
                                        size_t bufferRowBytes) {
    SkASSERT(texture);
    SkASSERT(buffer);

    if (!this->onCopyTextureToBuffer(texture.get(), srcRect, buffer.get(), bufferOffset,
                                     bufferRowBytes)) {
        return false;
    }

    this->trackResource(std::move(texture));
    this->trackResource(std::move(buffer));
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::copyBufferToTexture(const Buffer* buffer,
                                        sk_sp<Texture> texture,
                                        const BufferTextureCopyData* copyData,
                                        int count) {
    SkASSERT(buffer);
    SkASSERT(this->isResourceTracked(buffer));
    SkASSERT(texture);
    SkASSERT(count > 0 && copyData);

    if (!this->onCopyBufferToTexture(buffer, texture.get(), copyData, count)) {
        return false;
    }

    this->trackResource(std::move(texture));
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::copyTextureToTexture(sk_sp<Texture> src,
                                         SkIRect srcRect,
                                         sk_sp<Texture> dst,
                                         SkIPoint dstPoint,
                                         int mipLevel) {
    SkASSERT(src);
    SkASSERT(dst);
    if (!skia_rs_graphite_tasks_cb_validate_copy_t2t(
                src->textureInfo().isProtected() == Protected::kYes,
                dst->textureInfo().isProtected() == Protected::kYes)) {
        SKIA_LOG_E("Can't copy from protected memory to non-protected");
        return false;
    }

    if (!this->onCopyTextureToTexture(src.get(), srcRect, dst.get(), dstPoint, mipLevel)) {
        return false;
    }

    this->trackResource(std::move(src));
    this->trackResource(std::move(dst));
    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::synchronizeBufferToCpu(sk_sp<Buffer> buffer) {
    SkASSERT(buffer);

    bool didResultInWork = false;
    if (!this->onSynchronizeBufferToCpu(buffer.get(), &didResultInWork)) {
        return false;
    }

    if (didResultInWork) {
        this->trackResource(std::move(buffer));
        SkDEBUGCODE(fHasWork = true;)
        fNumPendingCommands++;
    }

    return true;
}

bool CommandBuffer::clearBuffer(const Buffer* buffer, size_t offset, size_t size) {
    SkASSERT(buffer);
    SkASSERT(this->isResourceTracked(buffer));

    if (!this->onClearBuffer(buffer, offset, size)) {
        return false;
    }

    SkDEBUGCODE(fHasWork = true;)
    fNumPendingCommands++;
    return true;
}

bool CommandBuffer::setReplayTranslationAndClip(const SkIVector& translation,
                                                const SkIRect& clip,
                                                const SkIRect& renderTargetBounds) {
    fReplayTranslation = translation;
    RsIRect outBounds;
    bool ok = skia_rs_graphite_tasks_cb_set_replay_translation_and_clip(
            to_rs(translation), to_rs(clip), to_rs(renderTargetBounds), &outBounds);
    fRenderTargetBounds = from_rs(outBounds);
    return ok;
}

// ============================================================================
// GpuWorkSubmission (`src/gpu/graphite/GpuWorkSubmission.cpp`)
// ============================================================================

GpuWorkSubmission::GpuWorkSubmission(std::unique_ptr<CommandBuffer> cmdBuffer,
                                     QueueManager* queueManager)
        : GpuWorkSubmission(std::move(cmdBuffer), /*protectedCmdBuffer=*/nullptr, queueManager) {}

GpuWorkSubmission::GpuWorkSubmission(std::unique_ptr<CommandBuffer> cmdBuffer,
                                     std::unique_ptr<CommandBuffer> protectedCmdBuffer,
                                     QueueManager* queueManager)
        : fCommandBuffer(std::move(cmdBuffer))
        , fProtectedCommandBuffer(std::move(protectedCmdBuffer))
        , fQueueManager(queueManager) {
    SkASSERT(!fProtectedCommandBuffer ||
             fProtectedCommandBuffer->buffersToAsyncMapOnSubmit().empty());
    if (fCommandBuffer) {
        SkSpan<const sk_sp<Buffer>> buffers = fCommandBuffer->buffersToAsyncMapOnSubmit();
        if (!buffers.empty()) {
            fOutstandingAsyncMapCounter = sk_make_sp<SkRefCnt>();
            for (auto& buffer : buffers) {
                SkASSERT(!buffer->isUnmappable());
                fOutstandingAsyncMapCounter->ref();
                buffer->asyncMap(
                        [](GpuFinishedContext c, CallbackResult) {
                            static_cast<SkRefCnt*>(c)->unref();
                        },
                        fOutstandingAsyncMapCounter.get());
            }
        }
    }
}

GpuWorkSubmission::~GpuWorkSubmission() {
    auto cleanup = [this](std::unique_ptr<CommandBuffer>& commandBuffer) {
        if (commandBuffer) {
            commandBuffer->resetCommandBuffer();
            fQueueManager->returnCommandBuffer(std::move(commandBuffer));
        }
    };
    this->callFinishedProcs(/*success=*/true);
    cleanup(fCommandBuffer);
    cleanup(fProtectedCommandBuffer);
}

bool GpuWorkSubmission::isFinished(const SharedContext* sharedContext) {
    const bool backendFinished = this->onIsFinished(sharedContext);
    return skia_rs_graphite_tasks_submission_is_finished(
            backendFinished,
            fOutstandingAsyncMapCounter != nullptr,
            fOutstandingAsyncMapCounter ? fOutstandingAsyncMapCounter->unique() : true);
}

void GpuWorkSubmission::waitUntilFinished(const SharedContext* sharedContext) {
    this->onWaitUntilFinished(sharedContext);
    if (fOutstandingAsyncMapCounter) {
        while (!fOutstandingAsyncMapCounter->unique()) {
            fQueueManager->tick();
        }
    }
}

void GpuWorkSubmission::addFinishedProc(sk_sp<RefCntedCallback> finishedProc) {
    if (finishedProc) {
        fFinishedProcs.push_back(std::move(finishedProc));
    }
}

void GpuWorkSubmission::addFinishedProcs(
        skia_private::TArray<sk_sp<RefCntedCallback>> finishedProcs) {
    for (int i = 0; i < finishedProcs.size(); ++i) {
        if (finishedProcs[i]) {
            fFinishedProcs.push_back(std::move(finishedProcs[i]));
        }
    }
}

std::optional<GpuStats> GpuWorkSubmission::gpuStats() const {
    std::optional<GpuStats> unprotectedStats =
            fCommandBuffer ? fCommandBuffer->gpuStats() : std::nullopt;
    std::optional<GpuStats> protectedStats =
            fProtectedCommandBuffer ? fProtectedCommandBuffer->gpuStats() : std::nullopt;

    RsGpuStats uStats{
        unprotectedStats ? unprotectedStats->elapsedTime : 0,
        unprotectedStats ? unprotectedStats->numOcclusionPassSamples : 0,
    };
    RsGpuStats pStats{
        protectedStats ? protectedStats->elapsedTime : 0,
        protectedStats ? protectedStats->numOcclusionPassSamples : 0,
    };
    RsGpuStats merged{};
    if (!skia_rs_graphite_tasks_submission_merge_gpu_stats(
                unprotectedStats.has_value(), uStats,
                protectedStats.has_value(), pStats,
                &merged)) {
        return std::nullopt;
    }
    GpuStats result;
    result.elapsedTime = merged.elapsed_time;
    result.numOcclusionPassSamples = merged.num_occlusion_pass_samples;
    return result;
}

void GpuWorkSubmission::callFinishedProcs(bool success) {
    std::optional<GpuStats> stats = success ? this->gpuStats() : std::nullopt;
    uint32_t action = skia_rs_graphite_tasks_submission_finished_proc_action(
            success, stats.has_value());
    if (action == 0) {
        for (int i = 0; i < fFinishedProcs.size(); ++i) {
            fFinishedProcs[i]->setFailureResult();
        }
    } else if (action == 1) {
        for (int i = 0; i < fFinishedProcs.size(); ++i) {
            if (fFinishedProcs[i]->receivesGpuStats()) {
                fFinishedProcs[i]->setStats(*stats);
            }
        }
    }
    fFinishedProcs.clear();
}

// ============================================================================
// QueueManager (`src/gpu/graphite/QueueManager.cpp`)
// ============================================================================

static constexpr int kDefaultOutstandingAllocCnt = 8;

QueueManager::QueueManager(const SharedContext* sharedContext)
        : fSharedContext(sharedContext)
        , fOutstandingSubmissions(sizeof(OutstandingSubmission), kDefaultOutstandingAllocCnt) {}

QueueManager::~QueueManager() {
    for (int i = 0; i < fFinishedProcs.size(); ++i) {
        fFinishedProcs[i]->setFailureResult();
    }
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
    return isProtected == Protected::kNo ? &fAvailableCommandBuffers
                                         : &fAvailableProtectedCommandBuffers;
}

bool QueueManager::setupCommandBuffer(ResourceProvider* resourceProvider, Protected isProtected) {
    std::unique_ptr<CommandBuffer>& commandBuffer =
            isProtected == Protected::kNo ? fCurrentCommandBuffer
                                          : fCurrentProtectedCommandBuffer;
    if (!commandBuffer) {
        std::vector<std::unique_ptr<CommandBuffer>>* bufferList =
                this->getAvailableCommandBufferList(isProtected);
        if (!bufferList->empty()) {
            commandBuffer = std::move(bufferList->back());
            bufferList->pop_back();
            if (!commandBuffer->setNewCommandBufferResources()) {
                commandBuffer.reset();
            }
        }
    }
    if (!commandBuffer) {
        commandBuffer = this->getNewCommandBuffer(resourceProvider, isProtected);
    }
    if (!commandBuffer) {
        return false;
    }

    return true;
}

CommandBuffer* QueueManager::getCurrentCommandBuffer(Protected isProtected) {
    return isProtected == Protected::kNo ? fCurrentCommandBuffer.get()
                                         : fCurrentProtectedCommandBuffer.get();
}

Protected QueueManager::getDefaultProtectedness() {
    return skgpu::Protected(fSharedContext->caps()->protectedSupport());
}

InsertStatus QueueManager::addRecording(const InsertRecordingInfo& info, Context* context) {
    TRACE_EVENT0_ALWAYS("skia.gpu", "AddRecording");

    GpuStatsFlags activeStatsFlags = GpuStatsFlags::kNone;
    sk_sp<RefCntedCallback> callback;
    if (info.fFinishedWithStatsProc) {
        uint32_t activeRaw = 0;
        uint32_t unsupportedRaw = 0;
        skia_rs_graphite_tasks_qm_filter_gpu_stats_flags(
                static_cast<uint32_t>(info.fGpuStatsFlags),
                static_cast<uint32_t>(context->supportedGpuStats()),
                &activeRaw,
                &unsupportedRaw);
        activeStatsFlags = static_cast<GpuStatsFlags>(activeRaw);
        if (unsupportedRaw != 0) {
            SKIA_LOG_W("Requested GpuStats reporting (0x%x) but not supported by Context.",
                       unsupportedRaw);
        }
        callback = RefCntedCallback::Make(info.fFinishedWithStatsProc, info.fFinishedContext);
    } else if (info.fFinishedProc) {
        callback = RefCntedCallback::Make(info.fFinishedProc, info.fFinishedContext);
    }

#define RETURN_FAIL_IF(failureCase, status, fmt, ...)                   \
    if (failureCase) {                                                  \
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

    RETURN_FAIL_IF(!info.fRecording,
                   InsertStatus::kInvalidRecording,
                   "Cannot insert null Recording");

    uint32_t recorderID = info.fRecording->priv().recorderID();
    if (recorderID != SK_InvalidGenID) {
        uint32_t* recordingID = fLastAddedRecordingIDs.find(recorderID);
        bool inOrder = skia_rs_graphite_tasks_qm_check_recording_order(
                recorderID,
                recordingID != nullptr,
                recordingID ? *recordingID : 0,
                info.fRecording->priv().uniqueID());
        RETURN_FAIL_IF(!inOrder,
                       InsertStatus::kOutOfOrderRecording,
                       "Recordings are expected to be replayed in order");
        fLastAddedRecordingIDs.set(recorderID, info.fRecording->priv().uniqueID());
    }

    RETURN_FAIL_IF(info.fTargetSurface && !asSB(info.fTargetSurface)->isGraphiteBacked(),
                   InsertStatus::kInvalidRecording,
                   "Target surface passed into addRecording call is not Graphite-backed");

    SIMULATE_FAIL(InsertStatus::kInvalidRecording);

    auto resourceProvider = context->priv().resourceProvider();
    RETURN_FAIL_IF(!this->setupCommandBuffer(resourceProvider, fSharedContext->isProtected()),
                   InsertStatus::kAddCommandsFailed,
                   "CommandBuffer creation failed");

    TextureProxy* deferredTargetProxy = info.fRecording->priv().deferredTargetProxy();
    AutoDeinstantiateTextureProxy autoDeinstantiateTargetProxy(deferredTargetProxy);
    const Texture* replayTarget = nullptr;
    if (deferredTargetProxy) {
        RETURN_FAIL_IF(!info.fTargetSurface,
                       InsertStatus::kPromiseImageInstantiationFailed,
                       "No surface provided to instantiate deferred replay target");

        replayTarget = info.fRecording->priv().setupDeferredTarget(
                resourceProvider,
                static_cast<Surface*>(info.fTargetSurface),
                info.fTargetTranslation,
                info.fTargetClip);

        RETURN_FAIL_IF(!replayTarget,
                       InsertStatus::kPromiseImageInstantiationFailed,
                       "Failed to set up deferred replay target");
    }

    RETURN_FAIL_IF(info.fRecording->priv().hasNonVolatileLazyProxies() &&
                   !info.fRecording->priv().instantiateNonVolatileLazyProxies(resourceProvider),
                   InsertStatus::kPromiseImageInstantiationFailed,
                   "Non-volatile PromiseImage instantiation has failed");

    RETURN_FAIL_IF(info.fRecording->priv().hasVolatileLazyProxies() &&
                   !info.fRecording->priv().instantiateVolatileLazyProxies(resourceProvider),
                   InsertStatus::kPromiseImageInstantiationFailed,
                   "Volitile PromiseImage instantiation has failed");

    SIMULATE_FAIL(InsertStatus::kPromiseImageInstantiationFailed);

    CommandBuffer* activeCmdBuffer =
            this->getCurrentCommandBuffer(fSharedContext->isProtected());
    if (activeStatsFlags != GpuStatsFlags::kNone) {
        if (!activeCmdBuffer->startStatsQuery(activeStatsFlags)) {
            activeStatsFlags = GpuStatsFlags::kNone;
        }
    }
    activeCmdBuffer->addWaitSemaphores(info.fNumWaitSemaphores, info.fWaitSemaphores);
    if (!info.fRecording->priv().addCommands(context,
                                             activeCmdBuffer,
                                             replayTarget,
                                             info.fTargetTranslation,
                                             info.fTargetClip)) {
        std::string failureMsg;
        const bool validPipelines = info.fRecording->priv().taskList()->visitPipelines(
                [&failureMsg](const GraphicsPipeline* pipeline) {
                    if (auto failure = pipeline->didAsyncCompilationFail()) {
                        failureMsg = *failure;
                        return false;
                    }
                    return true;
                });

        RETURN_FAIL_IF(validPipelines,
                       InsertStatus::kAddCommandsFailed,
                       "Adding Recording commands to the CommandBuffer has failed");
        RETURN_FAIL_IF(
                true,
                InsertStatus(InsertStatus::kAsyncShaderCompilesFailed, std::move(failureMsg)),
                "Async pipeline compiles failed, unable to add Recording commands");
    }

    SIMULATE_FAIL(InsertStatus::kAddCommandsFailed);
    SIMULATE_FAIL(InsertStatus::kAsyncShaderCompilesFailed);

    if (activeCmdBuffer) {
        activeCmdBuffer->addSignalSemaphores(info.fNumSignalSemaphores, info.fSignalSemaphores);
        if (info.fTargetTextureState) {
            activeCmdBuffer->prepareSurfaceForStateUpdate(info.fTargetSurface,
                                                          info.fTargetTextureState);
        }
        if (activeStatsFlags != GpuStatsFlags::kNone) {
            activeCmdBuffer->endStatsQuery(activeStatsFlags);
        }
    }

    info.fRecording->priv().moveFinishedProcsTo(fFinishedProcs);
    if (callback) {
        fFinishedProcs.push_back(std::move(callback));
    }

    info.fRecording->priv().deinstantiateVolatileLazyProxies();

    SkASSERT(info.fSimulatedStatus == InsertStatus::kSuccess);
    return InsertStatus(InsertStatus::kSuccess,
                        activeCmdBuffer->numPendingCommands(),
                        activeCmdBuffer->numPendingPasses());

#undef SIMULATE_FAIL
#undef RETURN_FAIL_IF
}

bool QueueManager::addTask(Task* task, Context* context, Protected isProtected) {
    SkASSERT(task);
    if (!task) {
        SKIA_LOG_E("No valid Task passed into addTask call");
        return false;
    }

    if (!this->setupCommandBuffer(context->priv().resourceProvider(), isProtected)) {
        SKIA_LOG_E("CommandBuffer creation failed");
        return false;
    }

    CommandBuffer* activeCmdBuffer = this->getCurrentCommandBuffer(isProtected);
    if (task->addCommands(context, activeCmdBuffer, {}) == Task::Status::kFail) {
        SKIA_LOG_E("Adding Task commands to the CommandBuffer has failed");
        return false;
    }

    return true;
}

bool QueueManager::addFinishInfo(const InsertFinishInfo& info,
                                 ResourceProvider* resourceProvider,
                                 SkSpan<const sk_sp<Buffer>> buffersToAsyncMap) {
    sk_sp<RefCntedCallback> callback;
    if (info.fFinishedProc) {
        callback = RefCntedCallback::Make(info.fFinishedProc, info.fFinishedContext);
    }

    if (!this->setupCommandBuffer(resourceProvider, this->getDefaultProtectedness())) {
        if (callback) {
            callback->setFailureResult();
        }
        SKIA_LOG_E("CommandBuffer creation failed");
        return false;
    }

    CommandBuffer* activeCmdBuffer =
            this->getCurrentCommandBuffer(this->getDefaultProtectedness());
    if (callback) {
        fFinishedProcs.push_back(std::move(callback));
    }
    activeCmdBuffer->addBuffersToAsyncMapOnSubmit(buffersToAsyncMap);

    return true;
}

bool QueueManager::prepareBackendTextureForStateUpdate(const BackendTexture& texture,
                                                       const skgpu::MutableTextureState* newState,
                                                       ResourceProvider* resourceProvider) {
    if (!this->setupCommandBuffer(resourceProvider, texture.info().isProtected())) {
        SKIA_LOG_E("CommandBuffer creation failed");
        return false;
    }

    CommandBuffer* activeCmdBuffer = this->getCurrentCommandBuffer(texture.info().isProtected());
    activeCmdBuffer->prepareBackendTextureForStateUpdate(texture, newState);
    return true;
}

bool QueueManager::submitToGpu(const SubmitInfo& submitInfo) {
    TRACE_EVENT0_ALWAYS("skia.gpu", "SubmitToGPU");

    sk_sp<RefCntedCallback> callback;
    if (submitInfo.fFinishedProc) {
        callback = RefCntedCallback::Make(submitInfo.fFinishedProc, submitInfo.fFinishedContext);
    }

    uint32_t disposition = skia_rs_graphite_tasks_qm_decide_submit(
            fCurrentCommandBuffer != nullptr,
            fCurrentProtectedCommandBuffer != nullptr,
            callback != nullptr,
            !fOutstandingSubmissions.empty());

    if (disposition == 0) {
        SKIA_LOG_D("Submit called with no active command buffer!");
        return true;
    } else if (disposition == 1) {
        OutstandingSubmission* back =
                static_cast<OutstandingSubmission*>(fOutstandingSubmissions.back());
        (*back)->addFinishedProc(std::move(callback));
        return true;
    } else if (disposition == 2) {
        return true;
    }

    if (callback) {
        fFinishedProcs.push_back(std::move(callback));
    }

    auto submission = this->onSubmitToGpu(submitInfo);
    if (!submission) {
        for (int i = 0; i < fFinishedProcs.size(); ++i) {
            fFinishedProcs[i]->setFailureResult();
        }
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
        OutstandingSubmission* back =
                static_cast<OutstandingSubmission*>(fOutstandingSubmissions.back());
        if (back) {
            (*back)->waitUntilFinished(fSharedContext);
        }
    }

    OutstandingSubmission* front =
            static_cast<OutstandingSubmission*>(fOutstandingSubmissions.front());
    while (front && (*front)->isFinished(fSharedContext)) {
        fOutstandingSubmissions.pop_front();
        front->~OutstandingSubmission();
        front = static_cast<OutstandingSubmission*>(fOutstandingSubmissions.front());
    }
    SkASSERT(sync == SyncToCpu::kNo || fOutstandingSubmissions.empty());
}

void QueueManager::returnCommandBuffer(std::unique_ptr<CommandBuffer> commandBuffer) {
    std::vector<std::unique_ptr<CommandBuffer>>* bufferList =
            this->getAvailableCommandBufferList(commandBuffer->isProtected());
    bufferList->push_back(std::move(commandBuffer));
}

void QueueManager::addUploadBufferManagerRefs(UploadBufferManager* uploadManager,
                                              ResourceProvider* resourceProvider) {
    this->setupCommandBuffer(resourceProvider, Protected::kNo);
    SkASSERT(fCurrentCommandBuffer);
    uploadManager->transferToCommandBuffer(fCurrentCommandBuffer.get());
}

}  // namespace skgpu::graphite
