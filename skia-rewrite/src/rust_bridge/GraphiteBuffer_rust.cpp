/*
 * Copyright 2021 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.18 (`skia-rs-graphite-geom`),
// covering:
//   - src/gpu/graphite/buffer/Buffer.cpp
//   - src/gpu/graphite/buffer/BufferManager.cpp
//   - src/gpu/graphite/buffer/ClientMappedBufferManager.cpp
//   - src/gpu/graphite/buffer/UploadBufferManager.cpp

#include "src/gpu/graphite/buffer/Buffer.h"
#include "src/gpu/graphite/buffer/BufferManager.h"
#include "src/gpu/graphite/buffer/ClientMappedBufferManager.h"
#include "src/gpu/graphite/buffer/UploadBufferManager.h"

#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/Recording.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkMath.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTo.h"
#include "src/core/SkMessageBus.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/GlobalCache.h"
#include "src/gpu/graphite/QueueManager.h"
#include "src/gpu/graphite/RecordingPriv.h"
#include "src/gpu/graphite/Resource.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/gpu/graphite/task/ClearBuffersTask.h"
#include "src/gpu/graphite/task/CopyTask.h"
#include "src/gpu/graphite/task/Task.h"
#include "src/gpu/graphite/task/TaskList.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <tuple>
#include <utility>

DECLARE_SKMESSAGEBUS_MESSAGE(skgpu::graphite::ClientMappedBufferManager::BufferFinishedMessage,
                             skgpu::graphite::Context::ContextID,
                             false)

namespace {

struct RsUploadAllocPlan {
    uint8_t action;  // 0=Fail, 1=Dedicated, 2=ReuseExisting, 3=AllocateReused
    bool flush_old_reused;
    uint32_t alloc_size;
    uint32_t bind_offset;
    uint32_t bind_size;
    uint32_t new_reused_offset;
};

struct RsDrawBufferOptions {
    uint32_t vertex_buffer_min_size;
    uint32_t vertex_buffer_max_size;
    uint32_t index_buffer_size;
    uint32_t storage_buffer_min_size;
    uint32_t storage_buffer_max_size;
    bool use_exact_buff_sizes;
    bool allow_copying_gpu_only;
};

struct RsBufferCapsInfo {
    bool draw_buffer_can_be_mapped;
    uint32_t required_uniform_buffer_alignment;
    uint32_t required_storage_buffer_alignment;
    uint32_t required_transfer_buffer_alignment;
};

struct RsBufferStateConfig {
    uint8_t access_pattern;
    bool use_transfer_buffer;
    uint32_t min_alignment;
    uint32_t min_block_size;
    uint32_t max_block_size;
};

struct RsPrepStrideResult {
    uint32_t offset;
    uint32_t stride;
    uint32_t remaining;
};

struct RsSubAllocResetPlan {
    uint8_t action;  // 0=MappingFailed, 1=ReleaseScratch, 2=TransferToUsed, 3=StashAsAvailable
    uint32_t adjusted_transfer_size;
};

struct RsBufferGrowthPlan {
    uint32_t buffer_size;
    uint32_t new_last_buffer_size;
};

struct RsStaticVertexWriterParams {
    size_t size;
    size_t aligned_count;
    size_t required_alignment;
    size_t zero_byte_offset;
    uint32_t zero_byte_count;
};

struct RsStaticPrepPlan {
    bool valid;
    uint32_t align32;
    uint32_t aligned_size32;
    uint32_t new_total_required_bytes;
};

struct RsStaticCopyStep {
    uint32_t aligned_offset;
    uint32_t next_offset;
};

extern "C" {

bool skia_rs_graphite_geom_buffer_should_call_on_map(bool is_mapped);
bool skia_rs_graphite_geom_buffer_default_is_unmappable(bool is_mapped);
bool skia_rs_graphite_geom_client_mapped_should_post(uint32_t intended_recipient,
                                                     uint32_t potential_recipient);

void skia_rs_graphite_geom_upload_plan_bind_info(size_t required_bytes,
                                                 size_t required_alignment,
                                                 uint32_t min_alignment,
                                                 bool has_reused_buffer,
                                                 size_t reused_buffer_size,
                                                 uint32_t reused_buffer_offset,
                                                 RsUploadAllocPlan* out_plan);

void skia_rs_graphite_geom_buffer_state_config(int32_t buffer_type,
                                               bool is_gpu_only,
                                               const RsDrawBufferOptions* opts,
                                               const RsBufferCapsInfo* caps,
                                               RsBufferStateConfig* out_cfg);

uint32_t skia_rs_graphite_geom_buffer_minimum_alignment(int32_t buffer_type,
                                                        bool use_transfer_buffers,
                                                        const RsBufferCapsInfo* caps);

uint32_t skia_rs_graphite_geom_suballoc_initial_remaining(bool has_buffer,
                                                          size_t buffer_size,
                                                          uint32_t stride);

void skia_rs_graphite_geom_suballoc_prep_for_stride(bool has_buffer,
                                                    size_t buffer_size,
                                                    uint32_t min_alignment,
                                                    uint32_t cur_offset,
                                                    uint32_t cur_stride,
                                                    uint32_t cur_remaining,
                                                    size_t stride,
                                                    size_t align,
                                                    size_t min_count,
                                                    size_t headroom,
                                                    RsPrepStrideResult* out_res);

void skia_rs_graphite_geom_suballoc_plan_reset(bool mapping_failed,
                                               uint8_t shareable,
                                               bool same_as_available,
                                               uint32_t self_remaining_bytes,
                                               uint32_t available_remaining_bytes,
                                               uint32_t min_alignment,
                                               uint32_t cur_offset,
                                               RsSubAllocResetPlan* out_plan);

void skia_rs_graphite_geom_buffer_next_size(uint32_t required_bytes32,
                                            uint32_t min_block_size,
                                            uint32_t max_block_size,
                                            uint32_t last_buffer_size,
                                            RsBufferGrowthPlan* out_plan);

void skia_rs_graphite_geom_static_vertex_writer_params(size_t count,
                                                       size_t stride,
                                                       RsStaticVertexWriterParams* out_params);

void skia_rs_graphite_geom_static_plan_prepare(uint32_t min_alignment,
                                               uint32_t total_required_bytes,
                                               size_t required_bytes,
                                               size_t required_alignment,
                                               bool mapping_failed,
                                               RsStaticPrepPlan* out_plan);

void skia_rs_graphite_geom_static_copy_range_step(uint32_t cur_offset,
                                                  uint32_t min_alignment,
                                                  uint32_t required_alignment,
                                                  uint32_t src_size,
                                                  RsStaticCopyStep* out_step);

}  // extern "C"

RsBufferCapsInfo make_caps_info(const skgpu::graphite::Caps* caps) {
    return RsBufferCapsInfo{
            caps->drawBufferCanBeMapped(),
            SkTo<uint32_t>(caps->requiredUniformBufferAlignment()),
            SkTo<uint32_t>(caps->requiredStorageBufferAlignment()),
            SkTo<uint32_t>(caps->requiredTransferBufferAlignment()),
    };
}

RsDrawBufferOptions make_draw_opts(const skgpu::graphite::DrawBufferManager::Options& opts) {
    RsDrawBufferOptions out{};
    out.vertex_buffer_min_size = opts.fVertexBufferMinSize;
    out.vertex_buffer_max_size = opts.fVertexBufferMaxSize;
    out.index_buffer_size = opts.fIndexBufferSize;
    out.storage_buffer_min_size = opts.fStorageBufferMinSize;
    out.storage_buffer_max_size = opts.fStorageBufferMaxSize;
#if defined(GPU_TEST_UTILS)
    out.use_exact_buff_sizes = opts.fUseExactBuffSizes;
    out.allow_copying_gpu_only = opts.fAllowCopyingGpuOnly;
#else
    out.use_exact_buff_sizes = false;
    out.allow_copying_gpu_only = false;
#endif
    return out;
}

RsBufferStateConfig compute_state_cfg(skgpu::graphite::BufferType type,
                                      bool isGpuOnly,
                                      const skgpu::graphite::DrawBufferManager::Options& opts,
                                      const skgpu::graphite::Caps* caps) {
    RsDrawBufferOptions rsOpts = make_draw_opts(opts);
    RsBufferCapsInfo rsCaps = make_caps_info(caps);
    RsBufferStateConfig cfg{};
    skia_rs_graphite_geom_buffer_state_config(
            static_cast<int32_t>(type), isGpuOnly, &rsOpts, &rsCaps, &cfg);
    return cfg;
}

}  // anonymous namespace

namespace skgpu::graphite {

static_assert(static_cast<int32_t>(BufferType::kVertex) == 0);
static_assert(static_cast<int32_t>(BufferType::kIndex) == 1);
static_assert(static_cast<int32_t>(BufferType::kXferCpuToGpu) == 2);
static_assert(static_cast<int32_t>(BufferType::kXferGpuToCpu) == 3);
static_assert(static_cast<int32_t>(BufferType::kUniform) == 4);
static_assert(static_cast<int32_t>(BufferType::kStorage) == 5);
static_assert(static_cast<int32_t>(BufferType::kQuery) == 6);
static_assert(static_cast<int32_t>(BufferType::kIndirect) == 7);
static_assert(static_cast<int32_t>(BufferType::kVertexStorage) == 8);
static_assert(static_cast<int32_t>(BufferType::kIndexStorage) == 9);

static_assert(static_cast<uint8_t>(AccessPattern::kGpuOnly) == 0);
static_assert(static_cast<uint8_t>(AccessPattern::kHostVisible) == 1);
static_assert(static_cast<uint8_t>(AccessPattern::kGpuOnlyCopySrc) == 2);

static_assert(static_cast<uint8_t>(Shareable::kNo) == 0);
static_assert(static_cast<uint8_t>(Shareable::kScratch) == 1);
static_assert(static_cast<uint8_t>(Shareable::kYes) == 2);

// ============================================================================
// 1. Buffer (`src/gpu/graphite/buffer/Buffer.cpp`)
// ============================================================================

void* Buffer::map() {
    SkASSERT(this->isUnmappable() || !this->sharedContext()->caps()->bufferMapsAreAsync());
    SkASSERT(this->isProtected() == Protected::kNo);
    if (skia_rs_graphite_geom_buffer_should_call_on_map(this->isMapped())) {
        this->onMap();
    }
    return fMapPtr;
}

void Buffer::asyncMap(GpuFinishedProc proc, GpuFinishedContext ctx) {
    SkASSERT(this->sharedContext()->caps()->bufferMapsAreAsync());
    SkASSERT(this->isProtected() == Protected::kNo);
    this->onAsyncMap(proc, ctx);
}

void Buffer::unmap() {
    SkASSERT(this->isUnmappable());
    this->onUnmap();
    fMapPtr = nullptr;
}

bool Buffer::isUnmappable() const {
    return skia_rs_graphite_geom_buffer_default_is_unmappable(this->isMapped());
}

void Buffer::onAsyncMap(GpuFinishedProc, GpuFinishedContext) {
    SkASSERT(!this->sharedContext()->caps()->bufferMapsAreAsync());
    SK_ABORT("Async buffer mapping not supported");
}

// ============================================================================
// 2. ClientMappedBufferManager (`src/gpu/graphite/buffer/ClientMappedBufferManager.cpp`)
// ============================================================================

bool SkShouldPostMessageToBus(const ClientMappedBufferManager::BufferFinishedMessage& m,
                              Context::ContextID potentialRecipient) {
    static_assert(sizeof(Context::ContextID) == sizeof(uint32_t));
    uint32_t intendedId = 0;
    uint32_t potentialId = 0;
    memcpy(&intendedId, &m.fIntendedRecipient, sizeof(uint32_t));
    memcpy(&potentialId, &potentialRecipient, sizeof(uint32_t));
    return skia_rs_graphite_geom_client_mapped_should_post(intendedId, potentialId);
}

// ============================================================================
// 3. UploadBufferManager (`src/gpu/graphite/buffer/UploadBufferManager.cpp`)
// ============================================================================

UploadBufferManager::UploadBufferManager(ResourceProvider* resourceProvider, const Caps* caps)
        : fResourceProvider(resourceProvider)
        , fMinAlignment(SkTo<uint32_t>(caps->requiredTransferBufferAlignment())) {}

UploadBufferManager::~UploadBufferManager() {}

std::tuple<TextureUploadWriter, BindBufferInfo> UploadBufferManager::getTextureUploadWriter(
        size_t requiredBytes, size_t requiredAlignment) {
    auto [bufferMapPtr, bindInfo] =
            this->makeBindInfo(requiredBytes, requiredAlignment, "TextureUploadBuffer");
    if (!bufferMapPtr) {
        return {TextureUploadWriter(), BindBufferInfo()};
    }

    return {TextureUploadWriter(bufferMapPtr, requiredBytes), bindInfo};
}

std::tuple<void* /*mappedPtr*/, BindBufferInfo> UploadBufferManager::makeBindInfo(
        size_t requiredBytes, size_t requiredAlignment, std::string_view label) {
    RsUploadAllocPlan plan{};
    skia_rs_graphite_geom_upload_plan_bind_info(requiredBytes,
                                                requiredAlignment,
                                                fMinAlignment,
                                                SkToBool(fReusedBuffer),
                                                fReusedBuffer ? fReusedBuffer->size() : 0,
                                                fReusedBufferOffset,
                                                &plan);

    switch (plan.action) {
        case 0:  // Fail
            return {nullptr, BindBufferInfo()};
        case 1: {  // Dedicated
            sk_sp<Buffer> buffer = fResourceProvider->findOrCreateNonShareableBuffer(
                    plan.alloc_size,
                    BufferType::kXferCpuToGpu,
                    AccessPattern::kHostVisible,
                    label);
            void* bufferMapPtr = buffer ? buffer->map() : nullptr;
            if (!bufferMapPtr) {
                return {nullptr, BindBufferInfo()};
            }
            BindBufferInfo bindInfo;
            bindInfo.fBuffer = buffer.get();
            bindInfo.fOffset = plan.bind_offset;
            bindInfo.fSize = plan.bind_size;
            fUsedBuffers.push_back(std::move(buffer));
            return {bufferMapPtr, bindInfo};
        }
        case 2: {  // ReuseExisting
            BindBufferInfo bindInfo;
            bindInfo.fBuffer = fReusedBuffer.get();
            bindInfo.fOffset = plan.bind_offset;
            bindInfo.fSize = plan.bind_size;

            void* bufferMapPtr = fReusedBuffer->map();
            SkASSERT(bufferMapPtr);
            bufferMapPtr = SkTAddOffset<void>(bufferMapPtr, plan.bind_offset);
            fReusedBufferOffset = plan.new_reused_offset;
            return {bufferMapPtr, bindInfo};
        }
        case 3: {  // AllocateReused
            if (plan.flush_old_reused && fReusedBuffer) {
                fUsedBuffers.push_back(std::move(fReusedBuffer));
            }
            fReusedBuffer = fResourceProvider->findOrCreateNonShareableBuffer(
                    plan.alloc_size,
                    BufferType::kXferCpuToGpu,
                    AccessPattern::kHostVisible,
                    label);
            fReusedBufferOffset = 0;
            if (!fReusedBuffer || !fReusedBuffer->map()) {
                fReusedBuffer = nullptr;
                return {nullptr, BindBufferInfo()};
            }

            BindBufferInfo bindInfo;
            bindInfo.fBuffer = fReusedBuffer.get();
            bindInfo.fOffset = plan.bind_offset;
            bindInfo.fSize = plan.bind_size;

            void* bufferMapPtr = fReusedBuffer->map();
            SkASSERT(bufferMapPtr);
            bufferMapPtr = SkTAddOffset<void>(bufferMapPtr, plan.bind_offset);
            fReusedBufferOffset = plan.new_reused_offset;
            return {bufferMapPtr, bindInfo};
        }
        default:
            SkUNREACHABLE;
    }
}

void UploadBufferManager::transferToRecording(Recording* recording) {
    for (sk_sp<Buffer>& buffer : fUsedBuffers) {
        buffer->unmap();
        recording->priv().addResourceRef(std::move(buffer));
    }
    fUsedBuffers.clear();

    if (fReusedBuffer) {
        fReusedBuffer->unmap();
        recording->priv().addResourceRef(std::move(fReusedBuffer));
    }
}

void UploadBufferManager::transferToCommandBuffer(CommandBuffer* commandBuffer) {
    for (sk_sp<Buffer>& buffer : fUsedBuffers) {
        buffer->unmap();
        commandBuffer->trackResource(std::move(buffer));
    }
    fUsedBuffers.clear();

    if (fReusedBuffer) {
        fReusedBuffer->unmap();
        commandBuffer->trackResource(std::move(fReusedBuffer));
    }
}

// ============================================================================
// 4. BufferSubAllocator (`src/gpu/graphite/buffer/BufferManager.cpp`)
// ============================================================================

BufferSubAllocator::BufferSubAllocator(DrawBufferManager* owner,
                                       int stateIndex,
                                       sk_sp<Buffer> buffer,
                                       BindBufferInfo transferBuffer,
                                       void* mappedPtr,
                                       size_t stride)
        : fOwner(owner)
        , fStateIndex(stateIndex)
        , fBuffer(std::move(buffer))
        , fTransferBuffer(transferBuffer)
        , fMappedPtr(mappedPtr)
        , fOffset(0)
        , fStride(SkTo<uint32_t>(stride)) {
    fRemaining = skia_rs_graphite_geom_suballoc_initial_remaining(
            SkToBool(fBuffer), fBuffer ? fBuffer->size() : 0, fStride);
    SkASSERT(fStride != 0);
}

BufferSubAllocator& BufferSubAllocator::operator=(BufferSubAllocator&& other) {
    if (this == &other) {
        return *this;
    }

    this->reset();

    fOwner = other.fOwner;
    fStateIndex = other.fStateIndex;
    fTransferBuffer = other.fTransferBuffer;
    fMappedPtr = other.fMappedPtr;
    fOffset = other.fOffset;
    fStride = other.fStride;
    fRemaining = other.fRemaining;

    fBuffer = std::move(other.fBuffer);
    SkASSERT(!other);
    return *this;
}

void BufferSubAllocator::prepForStride(size_t stride,
                                       size_t align,
                                       size_t minCount,
                                       size_t headroom) {
    SkASSERT(stride > 0 && align > 0);
    const uint32_t minAlignment =
            fBuffer ? fOwner->fCurrentBuffers[fStateIndex].fMinAlignment : 1;
    RsPrepStrideResult res{};
    skia_rs_graphite_geom_suballoc_prep_for_stride(SkToBool(fBuffer),
                                                   fBuffer ? fBuffer->size() : 0,
                                                   minAlignment,
                                                   fOffset,
                                                   fStride,
                                                   fRemaining,
                                                   stride,
                                                   align,
                                                   minCount,
                                                   headroom,
                                                   &res);
    fOffset = res.offset;
    fStride = res.stride;
    fRemaining = res.remaining;
}

void BufferSubAllocator::reset() {
    if (fBuffer) {
        SkASSERT(fOwner);

        DrawBufferManager::BufferState& state = fOwner->fCurrentBuffers[fStateIndex];
        RsSubAllocResetPlan plan{};
        skia_rs_graphite_geom_suballoc_plan_reset(
                fOwner->fMappingFailed,
                static_cast<uint8_t>(fBuffer->shareable()),
                state.fAvailableBuffer.fBuffer.get() == fBuffer.get(),
                this->remainingBytes(),
                state.fAvailableBuffer.remainingBytes(),
                state.fMinAlignment,
                fOffset,
                &plan);

        switch (plan.action) {
            case 0:  // MappingFailed
                fBuffer = nullptr;
                fRemaining = 0;
                fTransferBuffer = {};
                return;
            case 1:  // ReleaseScratch
                SkASSERT(state.fUnavailableScratchBuffers.contains(fBuffer.get()));
                state.fUnavailableScratchBuffers.remove(fBuffer.get());
                SkASSERT(!fTransferBuffer);
                fOwner->fUsedBuffers.emplace_back(std::move(fBuffer), BindBufferInfo{});
                break;
            case 2:  // TransferToUsed
                if (fTransferBuffer) {
                    fTransferBuffer.fSize = plan.adjusted_transfer_size;
                }
                fOwner->fUsedBuffers.emplace_back(std::move(fBuffer), fTransferBuffer);
                break;
            case 3:  // StashAsAvailable
                state.fAvailableBuffer = std::move(*this);
                break;
            default:
                SkUNREACHABLE;
        }

        fRemaining = 0;
        SkASSERT(!fBuffer);
    }
}

// ============================================================================
// 5. DrawBufferManager (`src/gpu/graphite/buffer/BufferManager.cpp`)
// ============================================================================

DrawBufferManager::BufferState::BufferState(BufferType type,
                                            const char* label,
                                            bool isGpuOnly,
                                            const Options& opts,
                                            const Caps* caps)
        : fType(type)
        , fAccessPattern(static_cast<AccessPattern>(
                  compute_state_cfg(type, isGpuOnly, opts, caps).access_pattern))
        , fUseTransferBuffer(compute_state_cfg(type, isGpuOnly, opts, caps).use_transfer_buffer)
        , fLabel(label)
        , fMinAlignment(compute_state_cfg(type, isGpuOnly, opts, caps).min_alignment)
        , fMinBlockSize(compute_state_cfg(type, isGpuOnly, opts, caps).min_block_size)
        , fMaxBlockSize(compute_state_cfg(type, isGpuOnly, opts, caps).max_block_size) {
    SkASSERT(SkIsPow2(fMinAlignment));
    SkASSERT(fMinBlockSize <= fMaxBlockSize);
}

sk_sp<Buffer> DrawBufferManager::BufferState::findOrCreateBuffer(ResourceProvider* provider,
                                                                 Shareable shareable,
                                                                 uint32_t byteCount) {
    if (shareable == Shareable::kScratch) {
        sk_sp<Buffer> scratchBuffer = provider->findOrCreateScratchBuffer(
                byteCount, fType, fAccessPattern, fLabel, fUnavailableScratchBuffers);
        if (scratchBuffer) {
            fUnavailableScratchBuffers.add(scratchBuffer.get());
        }
        return scratchBuffer;
    } else {
        return provider->findOrCreateNonShareableBuffer(byteCount, fType, fAccessPattern, fLabel);
    }
}

DrawBufferManager::DrawBufferManager(ResourceProvider* resourceProvider,
                                     const Caps* caps,
                                     UploadBufferManager* uploadManager,
                                     Options dbmOpts)
        : fResourceProvider(resourceProvider)
        , fCaps(caps)
        , fUploadManager(uploadManager)
        , fCurrentBuffers{{
            {BufferType::kVertex, "VertexBuffer", /*isGpuOnly=*/false, dbmOpts, caps},
            {BufferType::kIndex, "IndexBuffer", /*isGpuOnly=*/false, dbmOpts, caps},
            {BufferType::kUniform, "UniformBuffer", /*isGpuOnly=*/false, dbmOpts, caps},
            {BufferType::kStorage, "StorageBuffer", /*isGpuOnly=*/false, dbmOpts, caps},
            {BufferType::kStorage, "GPUOnlyStorageBuffer", /*isGpuOnly=*/true, dbmOpts, caps},
            {BufferType::kVertexStorage, "VertexStorageBuffer", /*isGpuOnly=*/true, dbmOpts, caps},
            {BufferType::kIndexStorage, "IndexStorageBuffer", /*isGpuOnly=*/true, dbmOpts, caps},
            {BufferType::kIndirect, "IndirectStorageBuffer", /*isGpuOnly=*/true, dbmOpts, caps}}} {}

DrawBufferManager::~DrawBufferManager() {
    for (auto& b : fCurrentBuffers) {
        b.fAvailableBuffer.reset();
    }
}

void DrawBufferManager::onFailedBuffer() {
    fMappingFailed = true;

    fClearList.clear();
    for (auto& state : fCurrentBuffers) {
        state.fAvailableBuffer.reset();
        state.fUnavailableScratchBuffers.reset();
        state.fLastBufferSize = 0;
    }

    for (auto& [buffer, _] : fUsedBuffers) {
        if (buffer->isMapped()) {
            buffer->unmap();
        }
    }
    fUsedBuffers.clear();
}

bool DrawBufferManager::transferToRecording(Recording* recording) {
    if (fMappingFailed) {
        SkASSERT(fUsedBuffers.empty() && fClearList.empty());
#if defined(SK_DEBUG)
        for (const auto& state : fCurrentBuffers) {
            SkASSERT(!SkToBool(state.fAvailableBuffer));
            SkASSERT(state.fUnavailableScratchBuffers.empty());
        }
#endif
        fMappingFailed = false;
        return false;
    }

    for (auto& state : fCurrentBuffers) {
        state.fAvailableBuffer.reset();
        SkASSERT(state.fUnavailableScratchBuffers.empty());
        state.fLastBufferSize = 0;
    }

    if (!fClearList.empty()) {
        recording->priv().taskList()->add(ClearBuffersTask::Make(std::move(fClearList)));
    }

    for (auto& [buffer, transferBuffer] : fUsedBuffers) {
        if (transferBuffer) {
            SkASSERT(buffer);
            SkASSERT(!fCaps->drawBufferCanBeMapped());
            size_t copySize = buffer->size();
            recording->priv().taskList()->add(
                    CopyBufferToBufferTask::Make(transferBuffer.fBuffer,
                                                 transferBuffer.fOffset,
                                                 std::move(buffer),
                                                 /*dstOffset=*/0,
                                                 copySize));
        } else {
            if (buffer->isMapped()) {
                buffer->unmap();
            }
            recording->priv().addResourceRef(std::move(buffer));
        }
    }

    fUsedBuffers.clear();
    return true;
}

BufferSubAllocator DrawBufferManager::getBuffer(int stateIndex,
                                                size_t count,
                                                size_t stride,
                                                size_t xtraAlignment,
                                                size_t headroom,
                                                ClearBuffer cleared,
                                                Shareable shareable) {
    BufferState& state = fCurrentBuffers[stateIndex];
    uint32_t requiredBytes32 =
            BufferAligner::ValidateCountAndStride(count, stride, headroom, state.fMinBlockSize);
    if (fMappingFailed || !requiredBytes32) {
        return {};
    }

    const bool supportCpuUpload =
            state.fAccessPattern == AccessPattern::kHostVisible || state.fUseTransferBuffer;
    SkASSERT(shareable == Shareable::kNo || !supportCpuUpload);

    if (shareable == Shareable::kNo) {
        state.fAvailableBuffer.resetForNewBinding();
        state.fAvailableBuffer.prepForStride(stride, xtraAlignment, count, headroom);
        if (state.fAvailableBuffer.availableWithStride() >= count) {
            SkASSERT(state.fAvailableBuffer.fBuffer);
            SkASSERT(state.fAvailableBuffer.fBuffer->shareable() == shareable);
            SkASSERT(SkToBool(state.fAvailableBuffer.fMappedPtr) == supportCpuUpload);
            return std::move(state.fAvailableBuffer);
        }

        state.fAvailableBuffer.reset();
    }

    RsBufferGrowthPlan growth{};
    skia_rs_graphite_geom_buffer_next_size(requiredBytes32,
                                           state.fMinBlockSize,
                                           state.fMaxBlockSize,
                                           state.fLastBufferSize,
                                           &growth);
    const uint32_t bufferSize = growth.buffer_size;
    state.fLastBufferSize = growth.new_last_buffer_size;

    sk_sp<Buffer> buffer = state.findOrCreateBuffer(fResourceProvider, shareable, bufferSize);
    if (!buffer) {
        this->onFailedBuffer();
        return {};
    }

    BindBufferInfo transferBuffer;
    void* mappedPtr = nullptr;
    if (supportCpuUpload) {
        if (state.fUseTransferBuffer) {
            std::tie(mappedPtr, transferBuffer) = fUploadManager->makeBindInfo(
                    buffer->size(),
                    fCaps->requiredTransferBufferAlignment(),
                    "TransferForDataBuffer");
        } else {
            mappedPtr = buffer->map();
        }

        if (!mappedPtr) {
            this->onFailedBuffer();
            return {};
        }
    }

    if (cleared == ClearBuffer::kYes) {
        fClearList.push_back(BindBufferInfo{buffer.get(), 0, bufferSize});
    }

    return BufferSubAllocator(
            this, stateIndex, std::move(buffer), transferBuffer, mappedPtr, stride);
}

// ============================================================================
// 6. StaticBufferManager (`src/gpu/graphite/buffer/BufferManager.cpp`)
// ============================================================================

namespace {
[[maybe_unused]] static constexpr uint32_t kMaxStaticDataSize = 7 << 10;

uint32_t static_min_alignment(BufferType type, const Caps* caps) {
    RsBufferCapsInfo rsCaps = make_caps_info(caps);
    return skia_rs_graphite_geom_buffer_minimum_alignment(
            static_cast<int32_t>(type), /*use_transfer_buffers=*/true, &rsCaps);
}
}  // anonymous namespace

StaticBufferManager::StaticBufferManager(ResourceProvider* resourceProvider, const Caps* caps)
        : fResourceProvider(resourceProvider)
        , fUploadManager(resourceProvider, caps)
        , fRequiredTransferAlignment(SkTo<uint32_t>(caps->requiredTransferBufferAlignment()))
        , fVertexBufferState(BufferType::kVertex, caps)
        , fIndexBufferState(BufferType::kIndex, caps) {}

StaticBufferManager::~StaticBufferManager() = default;

StaticBufferManager::BufferState::BufferState(BufferType type, const Caps* caps)
        : fBufferType(type)
        , fMinimumAlignment(static_min_alignment(type, caps))
        , fTotalRequiredBytes(0) {}

VertexWriter StaticBufferManager::getVertexWriter(size_t count,
                                                  size_t stride,
                                                  BindBufferInfo* binding) {
    RsStaticVertexWriterParams params{};
    skia_rs_graphite_geom_static_vertex_writer_params(count, stride, &params);
    void* data = this->prepareStaticData(
            &fVertexBufferState, params.size, params.required_alignment, binding);
    if (data && params.zero_byte_count > 0) {
        void* zPtr = SkTAddOffset<void>(data, params.zero_byte_offset);
        SK_UNSAFE_TODO(memset(zPtr, 0, params.zero_byte_count));
    }
    return VertexWriter{data, params.size};
}

VertexWriter StaticBufferManager::getIndexWriter(size_t size, BindBufferInfo* binding) {
    void* data = this->prepareStaticData(
            &fIndexBufferState, size, fIndexBufferState.fMinimumAlignment, binding);
    return VertexWriter{data, size};
}

void* StaticBufferManager::prepareStaticData(BufferState* state,
                                             size_t requiredBytes,
                                             size_t requiredAlignment,
                                             BindBufferInfo* target) {
    SkASSERT(target);
    *target = {nullptr, 0};

    RsStaticPrepPlan plan{};
    skia_rs_graphite_geom_static_plan_prepare(state->fMinimumAlignment,
                                              state->fTotalRequiredBytes,
                                              requiredBytes,
                                              requiredAlignment,
                                              fMappingFailed,
                                              &plan);
    if (!plan.valid) {
        return nullptr;
    }

    auto [transferMapPtr, transferBindInfo] = fUploadManager.makeBindInfo(
            plan.aligned_size32, fRequiredTransferAlignment, "TransferForStaticBuffer");
    if (!transferMapPtr) {
        SKIA_LOG_E("Failed to create or map transfer buffer that initializes static GPU data.");
        fMappingFailed = true;
        return nullptr;
    }

    state->fData.push_back({transferBindInfo,
                            target,
                            SkTo<uint32_t>(requiredAlignment),
#if defined(GPU_TEST_UTILS)
                            SkTo<uint32_t>(requiredBytes)
#endif
    });

    state->fTotalRequiredBytes = plan.new_total_required_bytes;
    return transferMapPtr;
}

bool StaticBufferManager::BufferState::createAndUpdateBindings(ResourceProvider* resourceProvider,
                                                               Context* context,
                                                               QueueManager* queueManager,
                                                               GlobalCache* globalCache,
                                                               std::string_view label) const {
    if (!fTotalRequiredBytes) {
        return true;
    }

    constexpr AccessPattern gpuAccessPattern =
#if defined(GPU_TEST_UTILS)
            AccessPattern::kGpuOnlyCopySrc;
#else
            AccessPattern::kGpuOnly;
#endif

    sk_sp<Buffer> staticBuffer = resourceProvider->findOrCreateNonShareableBuffer(
            fTotalRequiredBytes, fBufferType, gpuAccessPattern, label);
    if (!staticBuffer) {
        SKIA_LOG_E("Failed to create static buffer for type %d of size %u bytes.\n",
                   (int)fBufferType,
                   fTotalRequiredBytes);
        return false;
    }

    uint32_t offset = 0;
    for (const CopyRange& data : fData) {
        RsStaticCopyStep step{};
        skia_rs_graphite_geom_static_copy_range_step(
                offset, fMinimumAlignment, data.fRequiredAlignment, data.fSource.fSize, &step);

        offset = step.aligned_offset;
        uint32_t size = data.fSource.fSize;
        data.fTarget->fBuffer = staticBuffer.get();
        data.fTarget->fOffset = offset;
        data.fTarget->fSize = size;

        auto copyTask = CopyBufferToBufferTask::Make(
                data.fSource.fBuffer,
                data.fSource.fOffset,
                sk_ref_sp(data.fTarget->fBuffer),
                data.fTarget->fOffset,
                size);
        if (!queueManager->addTask(copyTask.get(), context, Protected::kNo)) {
            SKIA_LOG_E("Failed to copy data to static buffer.\n");
            return false;
        }

        offset = step.next_offset;
    }

    SkASSERT(offset == fTotalRequiredBytes);
    globalCache->addStaticResource(std::move(staticBuffer));
    return true;
}

StaticBufferManager::FinishResult StaticBufferManager::finalize(Context* context,
                                                                QueueManager* queueManager,
                                                                GlobalCache* globalCache) {
    if (fMappingFailed) {
        return FinishResult::kFailure;
    }

    const size_t totalRequiredBytes =
            fVertexBufferState.fTotalRequiredBytes + fIndexBufferState.fTotalRequiredBytes;
    SkASSERT(totalRequiredBytes <= kMaxStaticDataSize);
    if (!totalRequiredBytes) {
        return FinishResult::kNoWork;
    }

    queueManager->addUploadBufferManagerRefs(&fUploadManager, context->priv().resourceProvider());

    if (!fVertexBufferState.createAndUpdateBindings(fResourceProvider,
                                                    context,
                                                    queueManager,
                                                    globalCache,
                                                    "StaticVertexBuffer")) {
        return FinishResult::kFailure;
    }

#if defined(GPU_TEST_UTILS)
    skia_private::TArray<GlobalCache::StaticVertexCopyRanges> statVertCopy;
    for (const CopyRange& data : fVertexBufferState.fData) {
        statVertCopy.push_back({data.fTarget->fOffset,
                                data.fUnalignedSize,
                                data.fTarget->fSize,
                                data.fRequiredAlignment});
    }
    globalCache->testingOnly_SetStaticVertexInfo(
            statVertCopy, fVertexBufferState.fData[0].fTarget->fBuffer);
#endif

    if (!fIndexBufferState.createAndUpdateBindings(fResourceProvider,
                                                   context,
                                                   queueManager,
                                                   globalCache,
                                                   "StaticIndexBuffer")) {
        return FinishResult::kFailure;
    }

    fVertexBufferState.reset();
    fIndexBufferState.reset();

    return FinishResult::kSuccess;
}

}  // namespace skgpu::graphite
