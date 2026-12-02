/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.27 C++/Rust FFI bridge (Graphite Dawn CommandBuffer, QueueManager,
// AsyncWait, ErrorChecker):
// Replaces 4 C++ files under `src/gpu/graphite/dawn/`:
//   DawnAsyncWait.cpp
//   DawnErrorChecker.cpp
//   DawnQueueManager.cpp
//   DawnCommandBuffer.cpp

#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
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

#include "webgpu/webgpu_cpp.h"  // NO_G3_REWRITE

#include <array>
#include <cstdint>
#include <limits>
#include <vector>

#if defined(__EMSCRIPTEN__)
#include <emscripten/version.h>

namespace wgpu {
using TexelCopyBufferInfo = ImageCopyBuffer;
using TexelCopyTextureInfo = ImageCopyTexture;
}  // namespace wgpu
#endif

#if defined(__EMSCRIPTEN__) &&                                                                    \
        ((__EMSCRIPTEN_major__ < 3) || (__EMSCRIPTEN_major__ == 3 && __EMSCRIPTEN_minor__ < 1) || \
         (__EMSCRIPTEN_major__ == 3 && __EMSCRIPTEN_minor__ == 1 && __EMSCRIPTEN_tiny__ < 48))
#define WGPU_TIMESTAMP_WRITES_DEFINED 0
#else
#define WGPU_TIMESTAMP_WRITES_DEFINED 1
#endif

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint32_t>(wgpu::ErrorType::NoError) == 1);
static_assert(static_cast<uint32_t>(wgpu::ErrorType::Validation) == 2);
static_assert(static_cast<uint32_t>(wgpu::ErrorType::OutOfMemory) == 3);
static_assert(static_cast<uint32_t>(wgpu::ErrorType::Internal) == 4);
static_assert(static_cast<uint32_t>(skgpu::graphite::DawnErrorType::kNoError) == 0b000);
static_assert(static_cast<uint32_t>(skgpu::graphite::DawnErrorType::kValidation) == 0b001);
static_assert(static_cast<uint32_t>(skgpu::graphite::DawnErrorType::kOutOfMemory) == 0b010);
static_assert(static_cast<uint32_t>(skgpu::graphite::DawnErrorType::kInternal) == 0b100);
static_assert(static_cast<uint8_t>(skgpu::graphite::UniformSlot::kCombinedUniforms) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::UniformSlot::kStorage) == 1);

namespace {

struct RsDawnIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct RsDawnErrorScopePopState {
    uint32_t error_mask;
    int32_t scope_idx;
};

struct RsDawnStatsQueryStartPlan {
    uint8_t allowed;
    size_t query_buffer_size;
    uint8_t needs_xfer_buffer;
    uint8_t write_cb_timestamp_begin;
    uint8_t reset_wrote_first_pass;
};

struct RsDawnStatsQueryEndPlan {
    uint8_t write_cb_timestamp_end;
    uint8_t abort_no_passes;
    uint8_t resolve_query_set;
    uint8_t copy_to_xfer_buffer;
    uint8_t queue_async_map;
};

struct RsDawnPassTimestampsPlan {
    uint8_t attach_timestamps;
    uint8_t set_beginning_of_pass;
    uint32_t beginning_index;
    uint32_t end_index;
    uint8_t new_wrote_first_pass;
};

struct RsDawnRenderPassInput {
    uint8_t has_color_texture;
    uint8_t has_resolve_texture;
    uint8_t has_depth_stencil_texture;

    uint8_t color_load_op;
    uint8_t color_store_op;
    uint8_t color_sample_count;
    int32_t color_width;
    int32_t color_height;

    uint8_t resolve_load_op;
    int32_t resolve_width;
    int32_t resolve_height;
    int32_t resolve_offset_x;
    int32_t resolve_offset_y;

    uint8_t ds_format;
    uint8_t ds_load_op;
    uint8_t ds_store_op;

    uint8_t render_pass_sample_count;
    RsDawnIRect render_area_bounds;

    uint32_t discard_load_op;
    uint32_t discard_store_op;
    uint8_t emulate_load_store_resolve;
    uint8_t has_resolve_texture_load_op;
    uint32_t resolve_texture_load_op;
    uint8_t supports_partial_load_resolve;
    uint8_t supports_render_pass_render_area;
    uint8_t supports_cb_timestamps;
    uint8_t has_timestamp_query_buffer;
    uint8_t wrote_first_pass_timestamps;
};

struct RsDawnRenderPassPlan {
    uint8_t attach_render_area;
    uint32_t render_area_x;
    uint32_t render_area_y;
    uint32_t render_area_w;
    uint32_t render_area_h;

    RsDawnPassTimestampsPlan timestamps;

    uint32_t color_load_op;
    uint32_t color_store_op;
    uint8_t emulate_load_store_resolve;

    uint8_t attach_partial_resolve_rect;
    uint32_t partial_color_offset_x;
    uint32_t partial_color_offset_y;
    uint32_t partial_resolve_offset_x;
    uint32_t partial_resolve_offset_y;
    uint32_t partial_width;
    uint32_t partial_height;

    uint8_t is_msaa_to_single_sampled;
    uint32_t msaa_rtss_sample_count;

    uint8_t ds_has_depth;
    uint32_t ds_depth_load_op;
    uint32_t ds_depth_store_op;
    uint8_t ds_has_stencil;
    uint32_t ds_stencil_load_op;
    uint32_t ds_stencil_store_op;
};

struct RsDawnEmulateLoadMsaaPlan {
    uint8_t load_resolve;
    uint32_t override_color_load_op;
    uint32_t override_color_store_op;
    RsDawnIRect msaa_area;
    RsDawnIRect resolve_area;
};

struct RsDawnSyncUniformBuffersPlan {
    uint8_t use_single_uniform_fast_path;
    uint32_t num_dynamic_offsets;
    uint32_t dynamic_offsets[3];
    uint32_t binding_indices[3];
    uint8_t slot_actions[3];
};

struct RsDawnTexSamplerBindEntry {
    uint32_t binding;
    uint8_t kind;
    int32_t command_index;
};

extern "C" {
uint8_t skia_rs_graphite_dawn_decide_yield_and_check(uint8_t has_tick,
                                                     uint8_t currently_signaled);
void skia_rs_graphite_dawn_error_scope_pop_init(RsDawnErrorScopePopState* state);
size_t skia_rs_graphite_dawn_error_scope_on_popped(RsDawnErrorScopePopState* state,
                                                   uint32_t wgpu_error_type,
                                                   uint8_t* out_scope_name_buf,
                                                   size_t out_scope_name_cap);

void skia_rs_graphite_dawn_plan_stats_query_start(uint8_t has_stats_query,
                                                  uint8_t draw_buffer_can_be_mapped,
                                                  uint8_t supports_cb_timestamps,
                                                  RsDawnStatsQueryStartPlan* out);
void skia_rs_graphite_dawn_plan_stats_query_end(uint8_t supports_cb_timestamps,
                                                uint8_t wrote_first_pass,
                                                uint8_t has_xfer_buffer,
                                                uint8_t buffer_maps_are_async,
                                                RsDawnStatsQueryEndPlan* out);
uint8_t skia_rs_graphite_dawn_compute_elapsed_time(uint64_t start_ts,
                                                   uint64_t end_ts,
                                                   uint64_t* out_elapsed);
void skia_rs_graphite_dawn_plan_pass_timestamps(uint8_t supports_cb_timestamps,
                                                uint8_t has_timestamp_query_buffer,
                                                uint8_t wrote_first_pass,
                                                RsDawnPassTimestampsPlan* out);

void skia_rs_graphite_dawn_plan_render_pass(const RsDawnRenderPassInput* input,
                                            RsDawnRenderPassPlan* out);
void skia_rs_graphite_dawn_plan_emulate_load_msaa(uint32_t intended_color_load_op,
                                                  uint8_t resolve_load_op,
                                                  RsDawnIRect render_area_bounds,
                                                  int32_t resolve_offset_x,
                                                  int32_t resolve_offset_y,
                                                  int32_t msaa_w,
                                                  int32_t msaa_h,
                                                  int32_t resolve_w,
                                                  int32_t resolve_h,
                                                  RsDawnEmulateLoadMsaaPlan* out);
uint32_t skia_rs_graphite_dawn_uniform_slot_to_index(uint8_t slot);
uint8_t skia_rs_graphite_dawn_bind_pipeline_needs_dst_copy(uint8_t dst_read_strategy,
                                                           int32_t num_frag_tex_samplers);
void skia_rs_graphite_dawn_plan_sync_uniform_buffers(uint8_t use_push_constants,
                                                     uint8_t use_storage_buffers,
                                                     uint8_t pipeline_uses_storage,
                                                     uint8_t pipeline_has_combined_uniforms,
                                                     uint8_t has_bound_0,
                                                     uint8_t has_bound_1,
                                                     uint8_t has_bound_2,
                                                     uint32_t offset_0,
                                                     uint32_t offset_1,
                                                     uint32_t offset_2,
                                                     uint8_t has_storage_fallback_texture,
                                                     RsDawnSyncUniformBuffersPlan* out);
size_t skia_rs_graphite_dawn_plan_bind_textures_and_samplers(
        int32_t num_cmd_tex_samplers,
        uint8_t dst_read_strategy,
        const uint8_t* is_static_sampler,
        size_t is_static_len,
        uint8_t* out_use_fast_path,
        RsDawnTexSamplerBindEntry* out_entries,
        size_t out_cap);
}  // extern "C"

RsDawnIRect to_rs_irect(const SkIRect& r) {
    return RsDawnIRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

SkIRect from_rs_irect(const RsDawnIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// 1. DawnAsyncWait (`src/gpu/graphite/dawn/DawnAsyncWait.cpp`)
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

bool DawnAsyncWait::mayBusyWait() const {
    return fSharedContext->caps()->allowCpuSync();
}

void DawnAsyncWait::busyWait() const {
    SkASSERT(fSharedContext->hasTick());
    while (!this->yieldAndCheck()) {}
}

// ============================================================================
// 2. DawnErrorChecker (`src/gpu/graphite/dawn/DawnErrorChecker.cpp`)
// ============================================================================

DawnErrorChecker::DawnErrorChecker(const DawnSharedContext* sharedContext)
        : fArmed(true), fSharedContext(sharedContext) {
    fSharedContext->device().PushErrorScope(wgpu::ErrorFilter::Validation);
    fSharedContext->device().PushErrorScope(wgpu::ErrorFilter::OutOfMemory);
    fSharedContext->device().PushErrorScope(wgpu::ErrorFilter::Internal);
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

    RsDawnErrorScopePopState popState{};
    skia_rs_graphite_dawn_error_scope_pop_init(&popState);

#if defined(__EMSCRIPTEN__)
    struct ErrorState {
        RsDawnErrorScopePopState* fPopState;
        DawnAsyncWait fWait;
        ErrorState(RsDawnErrorScopePopState* s, const DawnSharedContext* sc)
                : fPopState(s), fWait(sc) {}
    } errorState(&popState, fSharedContext);

    wgpu::ErrorCallback errorCallback = [](WGPUErrorType status, const char* msg, void* userData) {
        ErrorState* state = static_cast<ErrorState*>(userData);
        char scopeName[32]{};
        size_t n = skia_rs_graphite_dawn_error_scope_on_popped(
                state->fPopState,
                static_cast<uint32_t>(status),
                reinterpret_cast<uint8_t*>(scopeName),
                sizeof(scopeName) - 1);
        if (n > 0) {
            scopeName[n < sizeof(scopeName) ? n : sizeof(scopeName) - 1] = '\0';
            SKIA_LOG_E("Failed in error scope (%s): %s", scopeName, msg);
        }
        state->fWait.signal();
    };

    fSharedContext->device().PopErrorScope(errorCallback, &errorState);
    errorState.fWait.busyWait();
    errorState.fWait.reset();

    fSharedContext->device().PopErrorScope(errorCallback, &errorState);
    errorState.fWait.busyWait();
    errorState.fWait.reset();

    fSharedContext->device().PopErrorScope(errorCallback, &errorState);
    errorState.fWait.busyWait();
#else
    auto errorCallback = [](wgpu::PopErrorScopeStatus status,
                            wgpu::ErrorType type,
                            wgpu::StringView msg,
                            RsDawnErrorScopePopState* state) {
        SkASSERT(status == wgpu::PopErrorScopeStatus::Success);
        char scopeName[32]{};
        size_t n = skia_rs_graphite_dawn_error_scope_on_popped(
                state,
                static_cast<uint32_t>(type),
                reinterpret_cast<uint8_t*>(scopeName),
                sizeof(scopeName) - 1);
        if (n > 0) {
            scopeName[n < sizeof(scopeName) ? n : sizeof(scopeName) - 1] = '\0';
            SKIA_LOG_E("Failed in error scope (%s): %.*s",
                       scopeName,
                       static_cast<int>(msg.length),
                       msg.data);
        }
    };

    auto internalFuture = fSharedContext->device().PopErrorScope(
            wgpu::CallbackMode::WaitAnyOnly, errorCallback, &popState);
    auto oomFuture = fSharedContext->device().PopErrorScope(
            wgpu::CallbackMode::WaitAnyOnly, errorCallback, &popState);
    auto validationFuture = fSharedContext->device().PopErrorScope(
            wgpu::CallbackMode::WaitAnyOnly, errorCallback, &popState);

    wgpu::Instance instance = fSharedContext->instance();
    wgpu::WaitStatus status =
            instance.WaitAny(internalFuture, std::numeric_limits<uint64_t>::max());
    if (status != wgpu::WaitStatus::Success) {
        SKIA_LOG_E("Failed waiting for 'internal' error scope to pop.");
    }
    SkASSERT(status == wgpu::WaitStatus::Success);

    status = instance.WaitAny(oomFuture, std::numeric_limits<uint64_t>::max());
    if (status != wgpu::WaitStatus::Success) {
        SKIA_LOG_E("Failed waiting for 'out-of-memory' error scope to pop.");
    }
    SkASSERT(status == wgpu::WaitStatus::Success);

    status = instance.WaitAny(validationFuture, std::numeric_limits<uint64_t>::max());
    if (status != wgpu::WaitStatus::Success) {
        SKIA_LOG_E("Failed waiting for 'validation' error scope to pop.");
    }
    SkASSERT(status == wgpu::WaitStatus::Success);
#endif

    fArmed = false;
    return static_cast<DawnErrorType>(popState.error_mask);
}

// ============================================================================
// 3. DawnQueueManager (`src/gpu/graphite/dawn/DawnQueueManager.cpp`)
// ============================================================================

namespace {
#if defined(__EMSCRIPTEN__)
class DawnWorkSubmissionWithAsyncWait final : public GpuWorkSubmission {
public:
    DawnWorkSubmissionWithAsyncWait(std::unique_ptr<CommandBuffer> cmdBuffer,
                                    DawnQueueManager* queueManager,
                                    const DawnSharedContext* sharedContext)
            : GpuWorkSubmission(std::move(cmdBuffer), queueManager), fAsyncWait(sharedContext) {
        queueManager->dawnQueue().OnSubmittedWorkDone(
                [](WGPUQueueWorkDoneStatus, void* userData) {
                    static_cast<DawnAsyncWait*>(userData)->signal();
                },
                &fAsyncWait);
    }

private:
    bool onIsFinished(const SharedContext*) override { return fAsyncWait.yieldAndCheck(); }
    void onWaitUntilFinished(const SharedContext*) override { fAsyncWait.busyWait(); }

    DawnAsyncWait fAsyncWait;
};
#else
class DawnWorkSubmissionWithFuture final : public GpuWorkSubmission {
public:
    DawnWorkSubmissionWithFuture(std::unique_ptr<CommandBuffer> cmdBuffer,
                                 DawnQueueManager* queueManager)
            : GpuWorkSubmission(std::move(cmdBuffer), queueManager) {
        fSubmittedWorkDoneFuture = queueManager->dawnQueue().OnSubmittedWorkDone(
                wgpu::CallbackMode::WaitAnyOnly, [](wgpu::QueueWorkDoneStatus, wgpu::StringView) {});
    }

private:
    bool onIsFinished(const SharedContext* sharedContext) override {
        wgpu::FutureWaitInfo waitInfo{};
        waitInfo.future = fSubmittedWorkDoneFuture;
        const auto& instance = static_cast<const DawnSharedContext*>(sharedContext)->instance();
        if (instance.WaitAny(1, &waitInfo, /*timeoutNS=*/0) != wgpu::WaitStatus::Success) {
            return false;
        }
        return waitInfo.completed;
    }

    void onWaitUntilFinished(const SharedContext* sharedContext) override {
        wgpu::FutureWaitInfo waitInfo{};
        waitInfo.future = fSubmittedWorkDoneFuture;
        const auto& instance = static_cast<const DawnSharedContext*>(sharedContext)->instance();
        [[maybe_unused]] auto status =
                instance.WaitAny(1, &waitInfo, /*timeoutNS=*/std::numeric_limits<uint64_t>::max());
        SkASSERT(status == wgpu::WaitStatus::Success);
        SkASSERT(waitInfo.completed);
    }

    wgpu::Future fSubmittedWorkDoneFuture;
};
#endif
}  // namespace

DawnQueueManager::DawnQueueManager(wgpu::Queue queue, const SharedContext* sharedContext)
        : QueueManager(sharedContext), fQueue(std::move(queue)) {}

void DawnQueueManager::tick() const {
    this->dawnSharedContext()->tick();
}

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
    DawnCommandBuffer* dawnCmdBuffer = static_cast<DawnCommandBuffer*>(fCurrentCommandBuffer.get());
    auto wgpuCmdBuffer = dawnCmdBuffer->finishEncoding();
    if (!wgpuCmdBuffer) {
        return nullptr;
    }

    fQueue.Submit(/*commandCount=*/1, &wgpuCmdBuffer);

#if defined(__EMSCRIPTEN__)
    return std::make_unique<DawnWorkSubmissionWithAsyncWait>(
            std::move(fCurrentCommandBuffer), this, dawnSharedContext());
#else
    return std::make_unique<DawnWorkSubmissionWithFuture>(std::move(fCurrentCommandBuffer), this);
#endif
}

#if defined(GPU_TEST_UTILS)
void DawnQueueManager::startCapture() {}
void DawnQueueManager::stopCapture() {}
#endif

// ============================================================================
// 4. DawnCommandBuffer (`src/gpu/graphite/dawn/DawnCommandBuffer.cpp`)
// ============================================================================

std::unique_ptr<DawnCommandBuffer> DawnCommandBuffer::Make(
        const DawnSharedContext* sharedContext, DawnResourceProvider* resourceProvider) {
    std::unique_ptr<DawnCommandBuffer> cmdBuffer(
            new DawnCommandBuffer(sharedContext, resourceProvider));
    if (!cmdBuffer->setNewCommandBufferResources()) {
        return {};
    }
    return cmdBuffer;
}

DawnCommandBuffer::DawnCommandBuffer(const DawnSharedContext* sharedContext,
                                     DawnResourceProvider* resourceProvider)
        : CommandBuffer(Protected::kNo)
        , fSharedContext(sharedContext)
        , fResourceProvider(resourceProvider) {}

DawnCommandBuffer::~DawnCommandBuffer() {}

bool DawnCommandBuffer::startStatsQuery(GpuStatsFlags) {
    RsDawnStatsQueryStartPlan plan{};
    skia_rs_graphite_dawn_plan_stats_query_start(
            fHasStatsQuery ? 1 : 0,
            fSharedContext->caps()->drawBufferCanBeMapped() ? 1 : 0,
            fSharedContext->dawnCaps()->supportsCommandBufferTimestamps() ? 1 : 0,
            &plan);

    if (!plan.allowed) {
        SKIA_LOG_W(
                "startTimerQuery called more than once for the same command "
                "buffer. Currently, stats queries are only supported when "
                "each recording gets its own submission.");
        return false;
    }

    wgpu::QuerySet querySet = std::move(fTimestampQuerySet);

    auto buffer = fResourceProvider->findOrCreateDawnBuffer(
            plan.query_buffer_size, BufferType::kQuery, AccessPattern::kHostVisible, "TimerQuery");
    if (!buffer) {
        SKIA_LOG_W("Failed to create buffer for resolving results, timer query will "
                   "not be reported.");
        return false;
    }

    sk_sp<DawnBuffer> xferBuffer;
    if (plan.needs_xfer_buffer) {
        xferBuffer = fResourceProvider->findOrCreateDawnBuffer(plan.query_buffer_size,
                                                               BufferType::kXferGpuToCpu,
                                                               AccessPattern::kHostVisible,
                                                               "TimerQueryXfer");
        if (!xferBuffer) {
            SKIA_LOG_W("Failed to create buffer for transferring timestamp results, timer "
                       "query will not be reported.");
            return false;
        }
    }

    if (!querySet) {
        wgpu::QuerySetDescriptor descriptor;
        descriptor.count = 2;
        descriptor.label = "Command Buffer Timer Query";
        descriptor.type = wgpu::QueryType::Timestamp;
        descriptor.nextInChain = nullptr;
        querySet = fSharedContext->device().CreateQuerySet(&descriptor);
        if (!querySet) {
            SKIA_LOG_W("Failed to create query set, timer query will not be reported.");
            return false;
        }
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
    SkASSERT(fTimestampQuerySet);
    SkASSERT(fTimestampQueryBuffer);

    RsDawnStatsQueryEndPlan plan{};
    skia_rs_graphite_dawn_plan_stats_query_end(
            fSharedContext->dawnCaps()->supportsCommandBufferTimestamps() ? 1 : 0,
            fWroteFirstPassTimestamps ? 1 : 0,
            fTimestampQueryXferBuffer ? 1 : 0,
            fSharedContext->caps()->bufferMapsAreAsync() ? 1 : 0,
            &plan);

    if (plan.abort_no_passes) {
        fTimestampQueryBuffer = nullptr;
        fTimestampQueryXferBuffer = nullptr;
        return;
    }
    if (plan.write_cb_timestamp_end) {
        fCommandEncoder.WriteTimestamp(fTimestampQuerySet, 1);
    }
    if (plan.resolve_query_set) {
        fCommandEncoder.ResolveQuerySet(
                fTimestampQuerySet, 0, 2, fTimestampQueryBuffer->dawnBuffer(), 0);
    }
    if (plan.copy_to_xfer_buffer) {
        fCommandEncoder.CopyBufferToBuffer(fTimestampQueryBuffer->dawnBuffer(),
                                           0,
                                           fTimestampQueryXferBuffer->dawnBuffer(),
                                           0,
                                           fTimestampQueryBuffer->size());
        fTimestampQueryBuffer.reset();
    }
    if (plan.queue_async_map) {
        sk_sp<Buffer> buffer =
                fTimestampQueryXferBuffer ? fTimestampQueryXferBuffer : fTimestampQueryBuffer;
        this->addBuffersToAsyncMapOnSubmit({&buffer, 1});
    }
}

std::optional<GpuStats> DawnCommandBuffer::gpuStats() {
    auto& buffer = fTimestampQueryXferBuffer ? fTimestampQueryXferBuffer : fTimestampQueryBuffer;
    if (!buffer) {
        return {};
    }
    if (fSharedContext->caps()->bufferMapsAreAsync() && !buffer->isMapped()) {
        return {};
    }
    uint64_t* results = static_cast<uint64_t*>(buffer->map());
    if (!results) {
        SKIA_LOG_W("Failed to get timer query results because buffer couldn't be mapped.");
        return {};
    }
    uint64_t elapsed = 0;
    if (!skia_rs_graphite_dawn_compute_elapsed_time(results[0], SK_UNSAFE_TODO(results[1]), &elapsed)) {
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

    for (auto& bufferSlot : fBoundUniforms) {
        bufferSlot = {};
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
    } else {
        return static_cast<const DawnSampler*>(
                fSharedContext->globalCache()->getDynamicSampler(desc));
    }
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
                SkASSERT(std::holds_alternative<BindBufferInfo>(dispatch.fGlobalSizeOrIndirect));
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
    SkASSERT(!fActiveRenderPassEncoder);
    SkASSERT(!fActiveComputePassEncoder);

    const auto& colorInfo = renderPassDesc.fColorAttachment;
    const auto& resolveInfo = renderPassDesc.fColorResolveAttachment;
    const auto& depthStencilInfo = renderPassDesc.fDepthStencilAttachment;
    SkASSERT(colorTexture ? colorInfo.isCompatible(colorTexture->textureInfo())
                          : colorInfo.fFormat == TextureFormat::kUnsupported);
    SkASSERT(resolveTexture ? resolveInfo.isCompatible(resolveTexture->textureInfo())
                            : resolveInfo.fFormat == TextureFormat::kUnsupported);
    SkASSERT(depthStencilTexture ? depthStencilInfo.isCompatible(depthStencilTexture->textureInfo())
                                 : depthStencilInfo.fFormat == TextureFormat::kUnsupported);

    const DawnCaps* caps = fSharedContext->dawnCaps();
    auto resolveLoadOpOpt = caps->resolveTextureLoadOp();

    RsDawnRenderPassInput rsIn{};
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
    rsIn.ds_format = static_cast<uint8_t>(depthStencilInfo.fFormat);
    rsIn.ds_load_op = static_cast<uint8_t>(depthStencilInfo.fLoadOp);
    rsIn.ds_store_op = static_cast<uint8_t>(depthStencilInfo.fStoreOp);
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

    RsDawnRenderPassPlan plan{};
    skia_rs_graphite_dawn_plan_render_pass(&rsIn, &plan);

    wgpu::RenderPassDescriptor wgpuRenderPass = {};
    wgpu::RenderPassColorAttachment wgpuColorAttachment;
    wgpu::RenderPassDepthStencilAttachment wgpuDepthStencilAttachment;

#if !defined(__EMSCRIPTEN__)
    wgpu::DawnRenderPassSampleCount msaaRenderToSingleSampledDesc;
    wgpu::RenderPassDescriptorResolveRect wgpuPartialRect = {};
    wgpu::RenderPassRenderAreaRect wgpuRenderArea = {};

    if (plan.attach_render_area) {
        wgpuRenderArea.origin.x = plan.render_area_x;
        wgpuRenderArea.origin.y = plan.render_area_y;
        wgpuRenderArea.size.width = plan.render_area_w;
        wgpuRenderArea.size.height = plan.render_area_h;
        wgpuRenderPass.nextInChain = &wgpuRenderArea;
    }
#endif

#if WGPU_TIMESTAMP_WRITES_DEFINED
#if defined(__EMSCRIPTEN__)
    wgpu::RenderPassTimestampWrites wgpuTimestampWrites;
#else
    wgpu::PassTimestampWrites wgpuTimestampWrites;
#endif
    if (plan.timestamps.attach_timestamps) {
        SkASSERT(fTimestampQuerySet);
        wgpuTimestampWrites.querySet = fTimestampQuerySet;
        if (plan.timestamps.set_beginning_of_pass) {
            wgpuTimestampWrites.beginningOfPassWriteIndex = plan.timestamps.beginning_index;
        }
        fWroteFirstPassTimestamps = plan.timestamps.new_wrote_first_pass != 0;
        wgpuTimestampWrites.endOfPassWriteIndex = plan.timestamps.end_index;
        wgpuRenderPass.timestampWrites = &wgpuTimestampWrites;
    }
#else
    SkASSERT(!fTimestampQueryBuffer);
#endif

    if (colorTexture) {
        wgpuRenderPass.colorAttachments = &wgpuColorAttachment;
        wgpuRenderPass.colorAttachmentCount = 1;

        const auto* dawnColorTexture = static_cast<const DawnTexture*>(colorTexture);
        SkASSERT(dawnColorTexture->renderTextureView());
        wgpuColorAttachment.view = dawnColorTexture->renderTextureView();

        const std::array<float, 4>& clearColor = renderPassDesc.fClearColor;
        wgpuColorAttachment.clearValue = {
                clearColor[0], clearColor[1], clearColor[2], clearColor[3]};
        wgpuColorAttachment.loadOp = static_cast<wgpu::LoadOp>(plan.color_load_op);
        wgpuColorAttachment.storeOp = static_cast<wgpu::StoreOp>(plan.color_store_op);

        if (resolveTexture) {
            SkASSERT(resolveInfo.fStoreOp == StoreOp::kStore);
            const auto* dawnResolveTexture = static_cast<const DawnTexture*>(resolveTexture);
            SkASSERT(dawnResolveTexture->renderTextureView());
            wgpuColorAttachment.resolveTarget = dawnResolveTexture->renderTextureView();
            SkASSERT(wgpuColorAttachment.storeOp == caps->discardStoreOp());

            if (!plan.emulate_load_store_resolve) {
#if !defined(__EMSCRIPTEN__)
                if (plan.attach_partial_resolve_rect) {
                    wgpuPartialRect.colorOffsetX = plan.partial_color_offset_x;
                    wgpuPartialRect.colorOffsetY = plan.partial_color_offset_y;
                    wgpuPartialRect.resolveOffsetX = plan.partial_resolve_offset_x;
                    wgpuPartialRect.resolveOffsetY = plan.partial_resolve_offset_y;
                    wgpuPartialRect.width = plan.partial_width;
                    wgpuPartialRect.height = plan.partial_height;
                    wgpuPartialRect.nextInChain = wgpuRenderPass.nextInChain;
                    wgpuRenderPass.nextInChain = &wgpuPartialRect;
                } else
#endif
                {
                    SkASSERT(resolveOffset.isZero());
                }
            }
        } else {
#if defined(__EMSCRIPTEN__)
            SkASSERT(!plan.is_msaa_to_single_sampled);
#else
            if (plan.is_msaa_to_single_sampled) {
                SkASSERT(fSharedContext->device().HasFeature(
                        wgpu::FeatureName::MSAARenderToSingleSampled));
                msaaRenderToSingleSampledDesc.nextInChain = wgpuRenderPass.nextInChain;
                wgpuRenderPass.nextInChain = &msaaRenderToSingleSampledDesc;
                msaaRenderToSingleSampledDesc.sampleCount = plan.msaa_rtss_sample_count;
            }
#endif
        }
    }

    if (depthStencilTexture) {
        const auto* dawnDepthStencilTexture = static_cast<const DawnTexture*>(depthStencilTexture);
        SkASSERT(dawnDepthStencilTexture->renderTextureView());
        wgpuDepthStencilAttachment.view = dawnDepthStencilTexture->renderTextureView();

        if (plan.ds_has_depth) {
            wgpuDepthStencilAttachment.depthClearValue = renderPassDesc.fClearDepth;
            wgpuDepthStencilAttachment.depthLoadOp =
                    static_cast<wgpu::LoadOp>(plan.ds_depth_load_op);
            wgpuDepthStencilAttachment.depthStoreOp =
                    static_cast<wgpu::StoreOp>(plan.ds_depth_store_op);
        }
        if (plan.ds_has_stencil) {
            wgpuDepthStencilAttachment.stencilClearValue = renderPassDesc.fClearStencil;
            wgpuDepthStencilAttachment.stencilLoadOp =
                    static_cast<wgpu::LoadOp>(plan.ds_stencil_load_op);
            wgpuDepthStencilAttachment.stencilStoreOp =
                    static_cast<wgpu::StoreOp>(plan.ds_stencil_store_op);
        }
        wgpuRenderPass.depthStencilAttachment = &wgpuDepthStencilAttachment;
    }

    if (plan.emulate_load_store_resolve) {
        if (!this->emulateLoadMSAAFromResolveAndBeginRenderPassEncoder(
                    renderPassDesc,
                    wgpuRenderPass,
                    resolveOffset,
                    static_cast<const DawnTexture*>(colorTexture),
                    static_cast<const DawnTexture*>(resolveTexture))) {
            return false;
        }
    } else {
        fActiveRenderPassEncoder = fCommandEncoder.BeginRenderPass(&wgpuRenderPass);
    }

    return true;
}

bool DawnCommandBuffer::emulateLoadMSAAFromResolveAndBeginRenderPassEncoder(
        const RenderPassDesc& intendedRenderPassDesc,
        const wgpu::RenderPassDescriptor& intendedDawnRenderPassDesc,
        const SkIPoint& resolveOffset,
        const DawnTexture* msaaTexture,
        const DawnTexture* resolveTexture) {
    SkASSERT(!fActiveRenderPassEncoder);

    RsDawnEmulateLoadMsaaPlan plan{};
    skia_rs_graphite_dawn_plan_emulate_load_msaa(
            static_cast<uint32_t>(intendedDawnRenderPassDesc.colorAttachments[0].loadOp),
            static_cast<uint8_t>(intendedRenderPassDesc.fColorResolveAttachment.fLoadOp),
            to_rs_irect(fRenderAreaBounds),
            resolveOffset.x(),
            resolveOffset.y(),
            msaaTexture->dimensions().width(),
            msaaTexture->dimensions().height(),
            resolveTexture->dimensions().width(),
            resolveTexture->dimensions().height(),
            &plan);

    RenderPassDesc renderPassWithoutResolveDesc = intendedRenderPassDesc;
    renderPassWithoutResolveDesc.fColorResolveAttachment = {};

    wgpu::RenderPassColorAttachment dawnColorAttachmentWithoutResolve =
            intendedDawnRenderPassDesc.colorAttachments[0];
    dawnColorAttachmentWithoutResolve.resolveTarget = nullptr;
    dawnColorAttachmentWithoutResolve.storeOp =
            static_cast<wgpu::StoreOp>(plan.override_color_store_op);
    dawnColorAttachmentWithoutResolve.loadOp =
            static_cast<wgpu::LoadOp>(plan.override_color_load_op);

    wgpu::RenderPassDescriptor dawnRenderPassDescWithoutResolve = intendedDawnRenderPassDesc;
    dawnRenderPassDescWithoutResolve.colorAttachments = &dawnColorAttachmentWithoutResolve;
    dawnRenderPassDescWithoutResolve.colorAttachmentCount = 1;

    auto renderPassEncoder = fCommandEncoder.BeginRenderPass(&dawnRenderPassDescWithoutResolve);

    SkIRect msaaArea = from_rs_irect(plan.msaa_area);
    SkIRect resolveArea = from_rs_irect(plan.resolve_area);

    if (plan.load_resolve) {
        if (!this->doBlitWithDraw(renderPassEncoder,
                                  renderPassWithoutResolveDesc,
                                  resolveTexture->renderTextureView(),
                                  SampleCount::k1,
                                  resolveArea.topLeft(),
                                  msaaArea)) {
            renderPassEncoder.End();
            return false;
        }
    }

    fActiveRenderPassEncoder = renderPassEncoder;
    fResolveStepEmulationInfo = {msaaTexture, resolveTexture, msaaArea.topLeft(), resolveArea};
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

    RenderPassDesc intermediateRenderPassDesc = {};
    intermediateRenderPassDesc.fColorAttachment = {
            TextureInfoPriv::ViewFormat(fResolveStepEmulationInfo->fResolveTexture->textureInfo()),
            LoadOp::kLoad,
            StoreOp::kStore,
            SampleCount::k1};

    wgpu::RenderPassColorAttachment dawnIntermediateColorAttachment;
    dawnIntermediateColorAttachment.clearValue = {0.f, 0.f, 0.f, 0.f};
    dawnIntermediateColorAttachment.loadOp = wgpu::LoadOp::Load;
    dawnIntermediateColorAttachment.storeOp = wgpu::StoreOp::Store;
    dawnIntermediateColorAttachment.view =
            fResolveStepEmulationInfo->fResolveTexture->renderTextureView();

    wgpu::RenderPassDescriptor dawnIntermediateRenderPassDesc;
    dawnIntermediateRenderPassDesc.colorAttachmentCount = 1;
    dawnIntermediateRenderPassDesc.colorAttachments = &dawnIntermediateColorAttachment;

    auto renderPassEncoder = fCommandEncoder.BeginRenderPass(&dawnIntermediateRenderPassDesc);

    bool blitSucceeded = this->doBlitWithDraw(
            renderPassEncoder,
            intermediateRenderPassDesc,
            fResolveStepEmulationInfo->fMSAATexture->renderTextureView(),
            fResolveStepEmulationInfo->fMSAATexture->textureInfo().sampleCount(),
            fResolveStepEmulationInfo->fMSAAAOffset,
            fResolveStepEmulationInfo->fResolveArea);

    renderPassEncoder.End();
    fResolveStepEmulationInfo.reset();
    return blitSucceeded;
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
                if (!this->bindGraphicsPipeline(drawPass->getPipeline(bgp->fPipelineIndex)))
                    SK_UNLIKELY {
                    return false;
                }
                break;
            }
            case DrawPassCommands::Type::kSetBlendConstants: {
                auto sbc = static_cast<DrawPassCommands::SetBlendConstants*>(cmdPtr);
                this->setBlendConstants(sbc->fBlendConstants);
                break;
            }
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
            case DrawPassCommands::Type::kBindTexturesAndSamplers: {
                auto bts = static_cast<DrawPassCommands::BindTexturesAndSamplers*>(cmdPtr);
                this->bindTextureAndSamplers(*drawPass, *bts);
                break;
            }
            case DrawPassCommands::Type::kSetScissor: {
                auto ss = static_cast<DrawPassCommands::SetScissor*>(cmdPtr);
                this->setScissor(ss->fScissor);
                break;
            }
            case DrawPassCommands::Type::kDraw: {
                auto draw = static_cast<DrawPassCommands::Draw*>(cmdPtr);
                this->draw(draw->fType, draw->fBaseVertex, draw->fVertexCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexed: {
                auto draw = static_cast<DrawPassCommands::DrawIndexed*>(cmdPtr);
                this->drawIndexed(
                        draw->fType, draw->fBaseIndex, draw->fIndexCount, draw->fBaseVertex);
                break;
            }
            case DrawPassCommands::Type::kDrawInstanced: {
                auto draw = static_cast<DrawPassCommands::DrawInstanced*>(cmdPtr);
                this->drawInstanced(draw->fType,
                                    draw->fBaseVertex,
                                    draw->fVertexCount,
                                    draw->fBaseInstance,
                                    draw->fInstanceCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexedInstanced: {
                auto draw = static_cast<DrawPassCommands::DrawIndexedInstanced*>(cmdPtr);
                this->drawIndexedInstanced(draw->fType,
                                           draw->fBaseIndex,
                                           draw->fIndexCount,
                                           draw->fBaseVertex,
                                           draw->fBaseInstance,
                                           draw->fInstanceCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndirect: {
                auto draw = static_cast<DrawPassCommands::DrawIndirect*>(cmdPtr);
                this->drawIndirect(draw->fType);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexedIndirect: {
                auto draw = static_cast<DrawPassCommands::DrawIndexedIndirect*>(cmdPtr);
                this->drawIndexedIndirect(draw->fType);
                break;
            }
            case DrawPassCommands::Type::kAddBarrier: {
                SKIA_LOG_E("DawnCommandBuffer does not support the addition of barriers.");
                break;
            }
        }
    }

    return true;
}

bool DawnCommandBuffer::bindGraphicsPipeline(const GraphicsPipeline* graphicsPipeline) {
    SkASSERT(fActiveRenderPassEncoder);

    auto* dawnGraphicsPipeline = static_cast<const DawnGraphicsPipeline*>(graphicsPipeline);
    auto& wgpuPipeline = dawnGraphicsPipeline->dawnRenderPipeline();
    if (!wgpuPipeline) SK_UNLIKELY {
        return false;
    }
    fActiveGraphicsPipeline = dawnGraphicsPipeline;
    fActiveRenderPassEncoder.SetPipeline(wgpuPipeline);
    fBoundUniformBuffersDirty = true;

    if (skia_rs_graphite_dawn_bind_pipeline_needs_dst_copy(
                static_cast<uint8_t>(fActiveGraphicsPipeline->dstReadStrategy()),
                fActiveGraphicsPipeline->numFragTexturesAndSamplers())) {
        const auto* texture = static_cast<const DawnTexture*>(fDstCopy.first);
        const auto* sampler = static_cast<const DawnSampler*>(fDstCopy.second);
        wgpu::BindGroup bindGroup =
                fResourceProvider->findOrCreateSingleTextureSamplerBindGroup(sampler, texture);
        fActiveRenderPassEncoder.SetBindGroup(
                DawnGraphicsPipeline::kTextureBindGroupIndex, bindGroup);
    }

    return true;
}

void DawnCommandBuffer::bindUniformBuffer(const BindBufferInfo& info, UniformSlot slot) {
    SkASSERT(fActiveRenderPassEncoder);
    uint32_t bufferIndex = skia_rs_graphite_dawn_uniform_slot_to_index(static_cast<uint8_t>(slot));
    fBoundUniforms[bufferIndex] = info;
    fBoundUniformBuffersDirty = true;
}

void DawnCommandBuffer::bindInputBuffer(const Buffer* buffer,
                                        size_t offset,
                                        uint32_t bindingIndex) {
    SkASSERT(fActiveRenderPassEncoder);
    if (buffer) {
        auto dawnBuffer = static_cast<const DawnBuffer*>(buffer)->dawnBuffer();
        fActiveRenderPassEncoder.SetVertexBuffer(bindingIndex, dawnBuffer, offset);
    }
}

void DawnCommandBuffer::bindIndexBuffer(const Buffer* indexBuffer, size_t offset) {
    SkASSERT(fActiveRenderPassEncoder);
    if (indexBuffer) {
        auto dawnBuffer = static_cast<const DawnBuffer*>(indexBuffer)->dawnBuffer();
        fActiveRenderPassEncoder.SetIndexBuffer(dawnBuffer, wgpu::IndexFormat::Uint16, offset);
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
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(fActiveGraphicsPipeline);

    std::vector<uint8_t> isStatic(command.fNumTexSamplers, 0);
#if !defined(__EMSCRIPTEN__)
    for (int i = 0; i < command.fNumTexSamplers; ++i) {
        const auto* texture =
                static_cast<const DawnTexture*>(SK_UNSAFE_TODO(command.fTextures[i]->texture()));
        isStatic[i] = DawnDescriptorIsValid(texture->dawnTextureInfo().fYcbcrVkDescriptor) ? 1 : 0;
    }
#endif

    uint8_t useFastPath = 0;
    size_t entryCount = skia_rs_graphite_dawn_plan_bind_textures_and_samplers(
            command.fNumTexSamplers,
            static_cast<uint8_t>(fActiveGraphicsPipeline->dstReadStrategy()),
            isStatic.data(),
            isStatic.size(),
            &useFastPath,
            nullptr,
            0);

    const auto& groupLayouts = fActiveGraphicsPipeline->dawnGroupLayouts();
    wgpu::BindGroupLayout groupLayout = groupLayouts[DawnGraphicsPipeline::kTextureBindGroupIndex];

    wgpu::BindGroup bindGroup;
    if (useFastPath) {
        SkASSERT(fActiveGraphicsPipeline->numFragTexturesAndSamplers() == 2);
        SkASSERT(fActiveGraphicsPipeline->dstReadStrategy() != DstReadStrategy::kTextureCopy);
        const auto* texture = static_cast<const DawnTexture*>(command.fTextures[0]->texture());
        const auto* sampler = this->getSampler(command, 0);
        bindGroup = fResourceProvider->findOrCreateSingleTextureSamplerBindGroup(sampler, texture);
    } else {
        std::vector<RsDawnTexSamplerBindEntry> planEntries(entryCount);
        if (entryCount > 0) {
            skia_rs_graphite_dawn_plan_bind_textures_and_samplers(
                    command.fNumTexSamplers,
                    static_cast<uint8_t>(fActiveGraphicsPipeline->dstReadStrategy()),
                    isStatic.data(),
                    isStatic.size(),
                    &useFastPath,
                    planEntries.data(),
                    planEntries.size());
        }

        // Resolve samplers once per command index so immutable samplers are tracked cleanly.
        std::vector<const DawnSampler*> resolvedSamplers(command.fNumTexSamplers, nullptr);
        for (int i = 0; i < command.fNumTexSamplers; ++i) {
            resolvedSamplers[i] = this->getSampler(command, i);
        }

        std::vector<wgpu::BindGroupEntry> entries;
        entries.reserve(entryCount);
        for (const auto& pe : planEntries) {
            wgpu::BindGroupEntry entry;
            entry.binding = pe.binding;
            switch (pe.kind) {
                case 0:  // SAMPLER
                    entry.sampler = resolvedSamplers[pe.command_index]->dawnSampler();
                    break;
                case 1: {  // TEXTURE
                    const auto* tex = static_cast<const DawnTexture*>(
                            SK_UNSAFE_TODO(command.fTextures[pe.command_index]->texture()));
                    entry.textureView = tex->sampleTextureView();
                    break;
                }
                case 2:  // DST_COPY_SAMPLER
                    entry.sampler = static_cast<const DawnSampler*>(fDstCopy.second)->dawnSampler();
                    break;
                case 3:  // DST_COPY_TEXTURE
                    entry.textureView =
                            static_cast<const DawnTexture*>(fDstCopy.first)->sampleTextureView();
                    break;
            }
            entries.push_back(entry);
        }

        bindGroup = fResourceProvider->createBindGroup(entries, groupLayout);
    }

    fActiveRenderPassEncoder.SetBindGroup(DawnGraphicsPipeline::kTextureBindGroupIndex, bindGroup);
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

    RsDawnSyncUniformBuffersPlan plan{};
    skia_rs_graphite_dawn_plan_sync_uniform_buffers(
            usePushConstants ? 1 : 0,
            useStorageBuffers ? 1 : 0,
            fActiveGraphicsPipeline->usesStorageBuffer() ? 1 : 0,
            fActiveGraphicsPipeline->hasCombinedUniforms() ? 1 : 0,
            static_cast<bool>(fBoundUniforms[0]) ? 1 : 0,
            static_cast<bool>(fBoundUniforms[1]) ? 1 : 0,
            static_cast<bool>(fBoundUniforms[2]) ? 1 : 0,
            fBoundUniforms[0].fOffset,
            fBoundUniforms[1].fOffset,
            fBoundUniforms[2].fOffset,
            fBoundStorageFallbackTexture != nullptr ? 1 : 0,
            &plan);

    wgpu::BindGroup bindGroup;
    if (plan.use_single_uniform_fast_path) {
        const BindBufferInfo& bufferInfo =
                fBoundUniforms[DawnGraphicsPipeline::kCombinedUniformIndex];
        bindGroup = fResourceProvider->findOrCreateSingleUniformBindGroup(bufferInfo);
    } else {
        std::array<wgpu::BindGroupEntry, DawnGraphicsPipeline::kMaxNumUniformBuffers> entries{};
        for (size_t i = 0; i < DawnGraphicsPipeline::kMaxNumUniformBuffers; ++i) {
            entries[i].binding = plan.binding_indices[i];
            switch (plan.slot_actions[i]) {
                case 0:  // BIND_NULL_BUFFER
                    entries[i].buffer = fResourceProvider->getOrCreateNullBuffer();
                    break;
                case 1:  // BIND_UNIFORM_BUFFER
                    entries[i].size = fBoundUniforms[i].fSize;
                    entries[i].buffer =
                            static_cast<const DawnBuffer*>(fBoundUniforms[i].fBuffer)->dawnBuffer();
                    break;
                case 2:  // BIND_FALLBACK_TEXTURE
                    entries[i].textureView =
                            static_cast<const DawnTexture*>(fBoundStorageFallbackTexture)
                                    ->sampleTextureView();
                    break;
                case 3:  // BIND_NULL_TEXTURE
                    SkASSERT(!fActiveGraphicsPipeline->usesStorageBuffer());
                    entries[i].textureView = fResourceProvider->getOrCreateNullTextureView();
                    break;
            }
        }
        const auto& groupLayouts = fActiveGraphicsPipeline->dawnGroupLayouts();
        bindGroup = fResourceProvider->createBindGroup(
                entries, groupLayouts[DawnGraphicsPipeline::kUniformBufferBindGroupIndex]);
    }

    fActiveRenderPassEncoder.SetBindGroup(DawnGraphicsPipeline::kUniformBufferBindGroupIndex,
                                          bindGroup,
                                          plan.num_dynamic_offsets,
                                          plan.dynamic_offsets);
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
    } else if (binding == fBoundUniforms[DawnGraphicsPipeline::kIntrinsicUniformBufferIndex]) {
        return true;
    }
    fBoundUniforms[DawnGraphicsPipeline::kIntrinsicUniformBufferIndex] = binding;
    fBoundUniformBuffersDirty = true;
    return true;
}

bool DawnCommandBuffer::updateIntrinsicUniformsAsPushConstant(UniformDataBlock uniformData) {
#if !defined(__EMSCRIPTEN__)
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(uniformData.size() <= DawnGraphicsPipeline::kIntrinsicUniformSize);
    fActiveRenderPassEncoder.SetImmediates(0, uniformData.data(), uniformData.size());
    return true;
#else
    SkASSERT(false);
    return false;
#endif
}

void DawnCommandBuffer::setViewport(SkIRect viewport) {
    SkASSERT(fActiveRenderPassEncoder);
    fActiveRenderPassEncoder.SetViewport(
            viewport.x(), viewport.y(), viewport.width(), viewport.height(), 0, 1);
}

void DawnCommandBuffer::setBlendConstants(std::array<float, 4> blendConstants) {
    SkASSERT(fActiveRenderPassEncoder);
    wgpu::Color blendConst = {
            blendConstants[0], blendConstants[1], blendConstants[2], blendConstants[3]};
    fActiveRenderPassEncoder.SetBlendConstant(&blendConst);
}

void DawnCommandBuffer::draw(PrimitiveType type,
                             unsigned int baseVertex,
                             unsigned int vertexCount) {
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(fActiveGraphicsPipeline->primitiveType() == type);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.Draw(vertexCount, /*instanceCount=*/1, baseVertex);
}

void DawnCommandBuffer::drawIndexed(PrimitiveType type,
                                    unsigned int baseIndex,
                                    unsigned int indexCount,
                                    unsigned int baseVertex) {
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(fActiveGraphicsPipeline->primitiveType() == type);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.DrawIndexed(indexCount, /*instanceCount=*/1, baseIndex, baseVertex);
}

void DawnCommandBuffer::drawInstanced(PrimitiveType type,
                                      unsigned int baseVertex,
                                      unsigned int vertexCount,
                                      unsigned int baseInstance,
                                      unsigned int instanceCount) {
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(fActiveGraphicsPipeline->primitiveType() == type);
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
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(fActiveGraphicsPipeline->primitiveType() == type);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.DrawIndexed(
            indexCount, instanceCount, baseIndex, baseVertex, baseInstance);
}

void DawnCommandBuffer::drawIndirect(PrimitiveType type) {
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(fActiveGraphicsPipeline->primitiveType() == type);
    SkASSERT(fCurrentIndirectBuffer);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.DrawIndirect(fCurrentIndirectBuffer, fCurrentIndirectBufferOffset);
}

void DawnCommandBuffer::drawIndexedIndirect(PrimitiveType type) {
    SkASSERT(fActiveRenderPassEncoder);
    SkASSERT(fActiveGraphicsPipeline->primitiveType() == type);
    SkASSERT(fCurrentIndirectBuffer);
    (void)type;
    this->syncUniformBuffers();
    fActiveRenderPassEncoder.DrawIndexedIndirect(fCurrentIndirectBuffer,
                                                 fCurrentIndirectBufferOffset);
}

void DawnCommandBuffer::beginComputePass() {
    SkASSERT(!fActiveRenderPassEncoder);
    SkASSERT(!fActiveComputePassEncoder);

    wgpu::ComputePassDescriptor wgpuComputePassDescriptor = {};
#if WGPU_TIMESTAMP_WRITES_DEFINED
#if defined(__EMSCRIPTEN__)
    wgpu::ComputePassTimestampWrites wgpuTimestampWrites;
#else
    wgpu::PassTimestampWrites wgpuTimestampWrites;
#endif
    RsDawnPassTimestampsPlan tsPlan{};
    skia_rs_graphite_dawn_plan_pass_timestamps(
            fSharedContext->dawnCaps()->supportsCommandBufferTimestamps() ? 1 : 0,
            fTimestampQueryBuffer != nullptr ? 1 : 0,
            fWroteFirstPassTimestamps ? 1 : 0,
            &tsPlan);
    if (tsPlan.attach_timestamps) {
        SkASSERT(fTimestampQuerySet);
        wgpuTimestampWrites.querySet = fTimestampQuerySet;
        if (tsPlan.set_beginning_of_pass) {
            wgpuTimestampWrites.beginningOfPassWriteIndex = tsPlan.beginning_index;
        }
        fWroteFirstPassTimestamps = tsPlan.new_wrote_first_pass != 0;
        wgpuTimestampWrites.endOfPassWriteIndex = tsPlan.end_index;
        wgpuComputePassDescriptor.timestampWrites = &wgpuTimestampWrites;
    }
#else
    SkASSERT(!fTimestampQueryBuffer);
#endif
    fActiveComputePassEncoder = fCommandEncoder.BeginComputePass(&wgpuComputePassDescriptor);
}

void DawnCommandBuffer::bindComputePipeline(const ComputePipeline* computePipeline) {
    SkASSERT(fActiveComputePassEncoder);
    fActiveComputePipeline = static_cast<const DawnComputePipeline*>(computePipeline);
    fActiveComputePassEncoder.SetPipeline(fActiveComputePipeline->dawnComputePipeline());
}

void DawnCommandBuffer::bindDispatchResources(const DispatchGroup& group,
                                              const DispatchGroup::Dispatch& dispatch) {
    SkASSERT(fActiveComputePassEncoder);
    SkASSERT(fActiveComputePipeline);

    skia_private::TArray<wgpu::BindGroupEntry> entries;
    entries.reserve(dispatch.fBindings.size());

    for (const ResourceBinding& binding : dispatch.fBindings) {
        wgpu::BindGroupEntry& entry = entries.push_back();
        entry.binding = binding.fIndex;
        if (const BindBufferInfo* buffer = std::get_if<BindBufferInfo>(&binding.fResource)) {
            entry.buffer = static_cast<const DawnBuffer*>(buffer->fBuffer)->dawnBuffer();
            entry.offset = buffer->fOffset;
            entry.size = buffer->fSize;
        } else if (const TextureIndex* texIdx = std::get_if<TextureIndex>(&binding.fResource)) {
            const DawnTexture* texture =
                    static_cast<const DawnTexture*>(group.getTexture(texIdx->fValue));
            SkASSERT(texture);
            entry.textureView = texture->sampleTextureView();
        } else if (const SamplerIndex* samplerIdx = std::get_if<SamplerIndex>(&binding.fResource)) {
            const DawnSampler* sampler =
                    static_cast<const DawnSampler*>(group.getSampler(samplerIdx->fValue));
            entry.sampler = sampler->dawnSampler();
        } else {
            SK_ABORT("unsupported dispatch resource type");
        }
    }

    wgpu::BindGroupDescriptor desc;
    desc.layout = fActiveComputePipeline->dawnGroupLayout();
    desc.entryCount = entries.size();
    desc.entries = entries.data();

    auto bindGroup = fSharedContext->device().CreateBindGroup(&desc);
    fActiveComputePassEncoder.SetBindGroup(0, bindGroup);
}

void DawnCommandBuffer::dispatchWorkgroups(const WorkgroupSize& globalSize) {
    SkASSERT(fActiveComputePassEncoder);
    SkASSERT(fActiveComputePipeline);
    fActiveComputePassEncoder.DispatchWorkgroups(
            globalSize.fWidth, globalSize.fHeight, globalSize.fDepth);
}

void DawnCommandBuffer::dispatchWorkgroupsIndirect(const Buffer* indirectBuffer,
                                                   size_t indirectBufferOffset) {
    SkASSERT(fActiveComputePassEncoder);
    SkASSERT(fActiveComputePipeline);
    auto& wgpuIndirectBuffer = static_cast<const DawnBuffer*>(indirectBuffer)->dawnBuffer();
    fActiveComputePassEncoder.DispatchWorkgroupsIndirect(wgpuIndirectBuffer, indirectBufferOffset);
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
    SkASSERT(!fActiveRenderPassEncoder);
    SkASSERT(!fActiveComputePassEncoder);
    auto& wgpuBufferSrc = static_cast<const DawnBuffer*>(srcBuffer)->dawnBuffer();
    auto& wgpuBufferDst = static_cast<const DawnBuffer*>(dstBuffer)->dawnBuffer();
    fCommandEncoder.CopyBufferToBuffer(wgpuBufferSrc, srcOffset, wgpuBufferDst, dstOffset, size);
    return true;
}

bool DawnCommandBuffer::onCopyTextureToBuffer(const Texture* texture,
                                              SkIRect srcRect,
                                              const Buffer* buffer,
                                              size_t bufferOffset,
                                              size_t bufferRowBytes) {
    SkASSERT(!fActiveRenderPassEncoder);
    SkASSERT(!fActiveComputePassEncoder);

    const auto* wgpuTexture = static_cast<const DawnTexture*>(texture);
    auto& wgpuBuffer = static_cast<const DawnBuffer*>(buffer)->dawnBuffer();

    wgpu::TexelCopyTextureInfo src;
    src.texture = wgpuTexture->dawnTexture();
    src.origin.x = srcRect.x();
    src.origin.y = srcRect.y();
    src.aspect = wgpuTexture->dawnTextureInfo().fAspect;

    wgpu::TexelCopyBufferInfo dst;
    dst.buffer = wgpuBuffer;
    dst.layout.offset = bufferOffset;
    dst.layout.bytesPerRow = bufferRowBytes;

    wgpu::Extent3D copySize = {
            static_cast<uint32_t>(srcRect.width()), static_cast<uint32_t>(srcRect.height()), 1};
    fCommandEncoder.CopyTextureToBuffer(&src, &dst, &copySize);
    return true;
}

bool DawnCommandBuffer::onCopyBufferToTexture(const Buffer* buffer,
                                              const Texture* texture,
                                              const BufferTextureCopyData* copyData,
                                              int count) {
    SkASSERT(!fActiveRenderPassEncoder);
    SkASSERT(!fActiveComputePassEncoder);

    auto& wgpuTexture = static_cast<const DawnTexture*>(texture)->dawnTexture();
    auto& wgpuBuffer = static_cast<const DawnBuffer*>(buffer)->dawnBuffer();

    wgpu::TexelCopyBufferInfo src;
    src.buffer = wgpuBuffer;

    wgpu::TexelCopyTextureInfo dst;
    dst.texture = wgpuTexture;

    for (int i = 0; i < count; ++i) {
        src.layout.offset = SK_UNSAFE_TODO(copyData[i].fBufferOffset);
        src.layout.bytesPerRow = SK_UNSAFE_TODO(copyData[i].fBufferRowBytes);
        dst.origin.x = SK_UNSAFE_TODO(copyData[i].fRect.x());
        dst.origin.y = SK_UNSAFE_TODO(copyData[i].fRect.y());
        dst.mipLevel = SK_UNSAFE_TODO(copyData[i].fMipLevel);

        wgpu::Extent3D copySize = {
                static_cast<uint32_t>(SK_UNSAFE_TODO(copyData[i].fRect.width())),
                static_cast<uint32_t>(SK_UNSAFE_TODO(copyData[i].fRect.height())),
                1};
        fCommandEncoder.CopyBufferToTexture(&src, &dst, &copySize);
    }
    return true;
}

bool DawnCommandBuffer::onCopyTextureToTexture(const Texture* src,
                                               SkIRect srcRect,
                                               const Texture* dst,
                                               SkIPoint dstPoint,
                                               int mipLevel) {
    SkASSERT(!fActiveRenderPassEncoder);
    SkASSERT(!fActiveComputePassEncoder);

    auto& wgpuTextureSrc = static_cast<const DawnTexture*>(src)->dawnTexture();
    auto& wgpuTextureDst = static_cast<const DawnTexture*>(dst)->dawnTexture();

    wgpu::TexelCopyTextureInfo srcArgs;
    srcArgs.texture = wgpuTextureSrc;
    srcArgs.origin.x = srcRect.fLeft;
    srcArgs.origin.y = srcRect.fTop;

    wgpu::TexelCopyTextureInfo dstArgs;
    dstArgs.texture = wgpuTextureDst;
    dstArgs.origin.x = dstPoint.fX;
    dstArgs.origin.y = dstPoint.fY;
    dstArgs.mipLevel = mipLevel;

    wgpu::Extent3D copySize = {
            static_cast<uint32_t>(srcRect.width()), static_cast<uint32_t>(srcRect.height()), 1};
    fCommandEncoder.CopyTextureToTexture(&srcArgs, &dstArgs, &copySize);
    return true;
}

bool DawnCommandBuffer::onSynchronizeBufferToCpu(const Buffer*, bool*) {
    return true;
}

bool DawnCommandBuffer::onClearBuffer(const Buffer* buffer, size_t offset, size_t size) {
    SkASSERT(!fActiveRenderPassEncoder);
    SkASSERT(!fActiveComputePassEncoder);
    auto& wgpuBuffer = static_cast<const DawnBuffer*>(buffer)->dawnBuffer();
    fCommandEncoder.ClearBuffer(wgpuBuffer, offset, size);
    return true;
}

}  // namespace skgpu::graphite
