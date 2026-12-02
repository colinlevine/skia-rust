/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.23 (`skia-rs-graphite-tasks`),
// covering:
//   - src/gpu/graphite/compute/ComputeStep.cpp
//   - src/gpu/graphite/compute/DispatchGroup.cpp

#include "src/gpu/graphite/compute/ComputeStep.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"

#include "include/core/SkColorType.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"
#include "include/private/SkTo.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/ComputePipeline.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/Resource.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/Sampler.h"
#include "src/gpu/graphite/Texture.h"  // IWYU pragma: keep
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/buffer/BufferManager.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/gpu/graphite/task/ClearBuffersTask.h"

#include <cstdint>
#include <utility>

namespace {

struct RsComputeResourceDesc {
    uint32_t res_type;
    uint32_t flow;
    uint32_t policy;
    int32_t slot;
};

struct RsBindingAssigner {
    bool separate_sampler;
    bool textures_use_distinct_idx_ranges;
    uint32_t buffer_or_global_index;
    uint32_t tex_index;
};

static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::DataFlow::kPrivate) == 0);
static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::DataFlow::kShared) == 1);
static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourceType::kUniformBuffer) == 0);
static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourceType::kSampledTexture) == 6);
static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourcePolicy::kNone) == 0);
static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourcePolicy::kClear) == 1);
static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourcePolicy::kMapped) == 2);

extern "C" {
uint32_t skia_rs_graphite_tasks_compute_step_next_id();
bool skia_rs_graphite_tasks_compute_step_validate_slots(const RsComputeResourceDesc* descs,
                                                        size_t count);
uint32_t skia_rs_graphite_tasks_dispatch_plan_resource_slot_action(RsComputeResourceDesc desc,
                                                                   uint32_t existing_slot_kind);
uint32_t skia_rs_graphite_tasks_dispatch_assigner_next_sampler(RsBindingAssigner* assigner);
uint32_t skia_rs_graphite_tasks_dispatch_assigner_next_buffer(RsBindingAssigner* assigner);
uint32_t skia_rs_graphite_tasks_dispatch_assigner_next_texture(RsBindingAssigner* assigner);
bool skia_rs_graphite_tasks_dispatch_should_append_pipeline(bool has_last,
                                                            uint32_t last_unique_id,
                                                            uint32_t step_unique_id);
}  // extern "C"

inline RsComputeResourceDesc to_rs(const skgpu::graphite::ComputeStep::ResourceDesc& r) {
    return {
        static_cast<uint32_t>(r.fType),
        static_cast<uint32_t>(r.fFlow),
        static_cast<uint32_t>(r.fPolicy),
        static_cast<int32_t>(r.fSlot),
    };
}

inline uint32_t slot_kind(const skgpu::graphite::DispatchResourceOptional& v) {
    if (std::holds_alternative<skgpu::graphite::BindBufferInfo>(v)) {
        return 1;
    }
    if (std::holds_alternative<skgpu::graphite::TextureIndex>(v)) {
        return 2;
    }
    if (std::holds_alternative<skgpu::graphite::SamplerIndex>(v)) {
        return 3;
    }
    return 0;
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// ComputeStep (`src/gpu/graphite/compute/ComputeStep.cpp`)
// ============================================================================

ComputeStep::ComputeStep(std::string_view name,
                         WorkgroupSize localDispatchSize,
                         SkSpan<const ResourceDesc> resources,
                         SkSpan<const WorkgroupBufferDesc> workgroupBuffers,
                         Flags baseFlags)
        : fUniqueID(skia_rs_graphite_tasks_compute_step_next_id())
        , fFlags(baseFlags)
        , fName(name)
        , fResources(resources.data(), resources.size())
        , fWorkgroupBuffers(workgroupBuffers.data(), workgroupBuffers.size())
        , fLocalDispatchSize(localDispatchSize) {
#ifdef SK_DEBUG
    skia_private::STArray<16, RsComputeResourceDesc> rsDescs;
    rsDescs.reserve_exact(fResources.size());
    for (const ResourceDesc& r : fResources) {
        rsDescs.push_back(to_rs(r));
    }
    SkASSERT(skia_rs_graphite_tasks_compute_step_validate_slots(
            rsDescs.data(), static_cast<size_t>(rsDescs.size())));
#endif
}

void ComputeStep::prepareStorageBuffer(int, const ResourceDesc&, BufferWriter&&) const {
    SK_ABORT("ComputeSteps that initialize a mapped storage buffer must override "
             "prepareStorageBuffer()");
}

void ComputeStep::prepareUniformBuffer(int, const ResourceDesc&, UniformManager*) const {
    SK_ABORT("ComputeSteps that initialize a uniform buffer must override prepareUniformBuffer()");
}

std::string ComputeStep::computeSkSL() const {
    SK_ABORT("ComputeSteps must override computeSkSL() unless they support native shader source");
}

ComputeStep::NativeShaderSource ComputeStep::nativeShaderSource(NativeShaderFormat) const {
    SK_ABORT("ComputeSteps that support native shader source must override nativeShaderSource()");
}

size_t ComputeStep::calculateBufferSize(int, const ResourceDesc&) const {
    SK_ABORT("ComputeSteps that initialize a storage buffer must override calculateBufferSize()");
}

std::tuple<SkISize, SkColorType> ComputeStep::calculateTextureParameters(
        int, const ResourceDesc&) const {
    SK_ABORT("ComputeSteps that initialize a texture must override calculateTextureParameters()");
}

SamplerDesc ComputeStep::calculateSamplerParameters(int, const ResourceDesc&) const {
    SK_ABORT("ComputeSteps that initialize a sampler must override calculateSamplerParameters()");
}

WorkgroupSize ComputeStep::calculateGlobalDispatchSize() const {
    SK_ABORT("ComputeSteps must override calculateGlobalDispatchSize() unless "
             "the workgroup count is determined out-of-band");
}

// ============================================================================
// DispatchGroup (`src/gpu/graphite/compute/DispatchGroup.cpp`)
// ============================================================================

DispatchGroup::~DispatchGroup() = default;

bool DispatchGroup::prepareResources(ResourceProvider* resourceProvider) {
    fPipelines.reserve(fPipelines.size() + fPipelineDescs.size());
    for (const ComputePipelineDesc& desc : fPipelineDescs) {
        auto pipeline = resourceProvider->findOrCreateComputePipeline(desc);
        if (!pipeline) {
            SKIA_LOG_W("Failed to create ComputePipeline for dispatch group. Dropping group!");
            return false;
        }
        fPipelines.push_back(std::move(pipeline));
    }

    for (int i = 0; i < fTextures.size(); ++i) {
        if (!fTextures[i]->textureInfo().isValid()) {
            SKIA_LOG_W("Failed to validate bound texture. Dropping dispatch group!");
            return false;
        }
        if (!TextureProxy::InstantiateIfNotLazy(resourceProvider, fTextures[i].get())) {
            SKIA_LOG_W("Failed to instantiate bound texture. Dropping dispatch group!");
            return false;
        }
    }

    for (const SamplerDesc& desc : fSamplerDescs) {
        sk_sp<Sampler> sampler = resourceProvider->findOrCreateCompatibleSampler(desc);
        if (!sampler) {
            SKIA_LOG_W("Failed to create sampler. Dropping dispatch group!");
            return false;
        }
        fSamplers.push_back(std::move(sampler));
    }

    fPipelineDescs.clear();
    fSamplerDescs.clear();
    return true;
}

void DispatchGroup::addResourceRefs(CommandBuffer* commandBuffer) const {
    for (int i = 0; i < fPipelines.size(); ++i) {
        commandBuffer->trackResource(fPipelines[i]);
    }
    for (int i = 0; i < fTextures.size(); ++i) {
        commandBuffer->trackResource(fTextures[i]->refTexture());
    }
}

sk_sp<Task> DispatchGroup::snapChildTask() {
    if (fClearList.empty()) {
        return nullptr;
    }
    return ClearBuffersTask::Make(std::move(fClearList));
}

const Texture* DispatchGroup::getTexture(size_t index) const {
    SkASSERT(index < SkToSizeT(fTextures.size()));
    SkASSERT(fTextures[index]);
    SkASSERT(fTextures[index]->texture());
    return fTextures[index]->texture();
}

const Sampler* DispatchGroup::getSampler(size_t index) const {
    SkASSERT(index < SkToSizeT(fSamplers.size()));
    SkASSERT(fSamplers[index]);
    return fSamplers[index].get();
}

using Builder = DispatchGroup::Builder;

Builder::Builder(Recorder* recorder) : fObj(new DispatchGroup()), fRecorder(recorder) {
    SkASSERT(fRecorder);
}

bool Builder::appendStep(const ComputeStep* step, std::optional<WorkgroupSize> globalSize) {
    return this->appendStepInternal(step,
                                    globalSize ? *globalSize : step->calculateGlobalDispatchSize());
}

bool Builder::appendStepIndirect(const ComputeStep* step, BindBufferInfo indirectBuffer) {
    return this->appendStepInternal(step, indirectBuffer);
}

bool Builder::appendStepInternal(
        const ComputeStep* step,
        const std::variant<WorkgroupSize, BindBufferInfo>& globalSizeOrIndirect) {
    SkASSERT(fObj);
    SkASSERT(step);

    Dispatch dispatch;
    auto resources = step->resources();
    dispatch.fBindings.reserve(resources.size());

    const auto& bindingReqs = fRecorder->priv().caps()->resourceBindingRequirements();
    SkASSERT(!(bindingReqs.fSeparateTextureAndSamplerBinding &&
               bindingReqs.fComputeUsesDistinctIdxRangesForTextures));

    RsBindingAssigner assigner{
        bindingReqs.fSeparateTextureAndSamplerBinding,
        bindingReqs.fComputeUsesDistinctIdxRangesForTextures,
        0,
        0,
    };

    int nextIndex = 0;
    for (const ComputeStep::ResourceDesc& r : resources) {
        SkASSERT(r.fSlot == -1 || (r.fSlot >= 0 && r.fSlot < kMaxComputeDataFlowSlots));
        const int index = nextIndex++;

        DispatchResourceOptional* slot =
                (r.fFlow == ComputeStep::DataFlow::kShared)
                        ? SK_UNSAFE_TODO(&fOutputTable.fSharedSlots[r.fSlot])
                        : nullptr;
        uint32_t existingKind = slot ? slot_kind(*slot) : 0;
        uint32_t action =
                skia_rs_graphite_tasks_dispatch_plan_resource_slot_action(to_rs(r), existingKind);

        DispatchResourceOptional maybeResource;
        switch (action) {
            case 0: {  // AllocatePrivate
                SkASSERT(r.fType != ComputeStep::ResourceType::kReadOnlyTexture);
                SkASSERT(r.fType != ComputeStep::ResourceType::kSampledTexture);
                maybeResource = this->allocateResource(step, r, index);
                break;
            }
            case 1: {  // AllocateShared
                SkASSERT(slot);
                SkASSERT(r.fType != ComputeStep::ResourceType::kReadOnlyTexture);
                SkASSERT(r.fType != ComputeStep::ResourceType::kSampledTexture);
                maybeResource = this->allocateResource(step, r, index);
                *slot = maybeResource;
                break;
            }
            case 2:    // ReuseShared
            case 3: {  // ReuseSharedTextureAndAllocateSampler
                SkASSERT(slot);
#ifdef SK_DEBUG
                const TextureIndex* texIdx = std::get_if<TextureIndex>(slot);
                if (texIdx && r.fType == ComputeStep::ResourceType::kWriteOnlyStorageTexture) {
                    const TextureProxy* t = fObj->fTextures[texIdx->fValue].get();
                    SkASSERT(t);
                    auto [_, colorType] = step->calculateTextureParameters(index, r);
                    SkASSERT(t->textureInfo().canBeFulfilledBy(
                            fRecorder->priv().caps()->getDefaultStorageTextureInfo(colorType)));
                }
#endif
                maybeResource = *slot;
                if (action == 3) {
                    SkASSERT(std::holds_alternative<TextureIndex>(*slot));
                    auto samplerResource = this->allocateResource(step, r, index);
                    const SamplerIndex* samplerIdx = std::get_if<SamplerIndex>(&samplerResource);
                    SkASSERT(samplerIdx);
                    uint32_t samplerBindingIdx =
                            skia_rs_graphite_tasks_dispatch_assigner_next_sampler(&assigner);
                    dispatch.fBindings.push_back(
                            {static_cast<BindingIndex>(samplerBindingIdx), *samplerIdx});
                }
                break;
            }
            default:
                SkUNREACHABLE;
        }

        BindingIndex bindingIndex = 0;
        DispatchResource dispatchResource;
        if (const BindBufferInfo* buffer = std::get_if<BindBufferInfo>(&maybeResource)) {
            dispatchResource = *buffer;
            bindingIndex = skia_rs_graphite_tasks_dispatch_assigner_next_buffer(&assigner);
        } else if (const TextureIndex* texIdx = std::get_if<TextureIndex>(&maybeResource)) {
            dispatchResource = *texIdx;
            bindingIndex = skia_rs_graphite_tasks_dispatch_assigner_next_texture(&assigner);
        } else {
            SKIA_LOG_W("Failed to allocate resource for compute dispatch");
            return false;
        }
        dispatch.fBindings.push_back({bindingIndex, dispatchResource});
    }

    auto wgBufferDescs = step->workgroupBuffers();
    if (!wgBufferDescs.empty()) {
        dispatch.fWorkgroupBuffers.push_back_n(wgBufferDescs.size(), wgBufferDescs.data());
    }

    if (skia_rs_graphite_tasks_dispatch_should_append_pipeline(
                !fObj->fPipelineDescs.empty(),
                fObj->fPipelineDescs.empty() ? 0u : fObj->fPipelineDescs.back().uniqueID(),
                step->uniqueID())) {
        fObj->fPipelineDescs.push_back(ComputePipelineDesc(step));
    }

    dispatch.fPipelineIndex = fObj->fPipelineDescs.size() - 1;
    dispatch.fLocalSize = step->localDispatchSize();
    dispatch.fGlobalSizeOrIndirect = globalSizeOrIndirect;

    fObj->fDispatchList.push_back(std::move(dispatch));
    return true;
}

void Builder::assignSharedBuffer(BindBufferInfo buffer, unsigned int slot, ClearBuffer cleared) {
    SkASSERT(fObj);
    SkASSERT(buffer);
    SkASSERT(buffer.fSize);

    SK_UNSAFE_TODO(fOutputTable.fSharedSlots[slot]) = buffer;
    if (cleared == ClearBuffer::kYes) {
        fObj->fClearList.push_back(buffer);
    }
}

void Builder::assignSharedTexture(sk_sp<TextureProxy> texture, unsigned int slot) {
    SkASSERT(fObj);
    SkASSERT(texture);

    fObj->fTextures.push_back(std::move(texture));
    SK_UNSAFE_TODO(fOutputTable.fSharedSlots[slot]) = TextureIndex{fObj->fTextures.size() - 1u};
}

std::unique_ptr<DispatchGroup> Builder::finalize() {
    auto obj = std::move(fObj);
    fOutputTable.reset();
    return obj;
}

#if defined(GPU_TEST_UTILS)
void Builder::reset() {
    fOutputTable.reset();
    fObj.reset(new DispatchGroup);
}
#endif

BindBufferInfo Builder::getSharedBufferResource(unsigned int slot) const {
    SkASSERT(fObj);

    BindBufferInfo info;
    if (const BindBufferInfo* slotValue =
                std::get_if<BindBufferInfo>(SK_UNSAFE_TODO(&fOutputTable.fSharedSlots[slot]))) {
        info = *slotValue;
    }
    return info;
}

sk_sp<TextureProxy> Builder::getSharedTextureResource(unsigned int slot) const {
    SkASSERT(fObj);

    const TextureIndex* idx =
            std::get_if<TextureIndex>(SK_UNSAFE_TODO(&fOutputTable.fSharedSlots[slot]));
    if (!idx) {
        return nullptr;
    }

    SkASSERT(idx->fValue < SkToSizeT(fObj->fTextures.size()));
    return fObj->fTextures[idx->fValue];
}

DispatchResourceOptional Builder::allocateResource(const ComputeStep* step,
                                                   const ComputeStep::ResourceDesc& resource,
                                                   int resourceIdx) {
    SkASSERT(step);
    SkASSERT(fObj);
    using Type = ComputeStep::ResourceType;
    using ResourcePolicy = ComputeStep::ResourcePolicy;

    DrawBufferManager* bufferMgr = fRecorder->priv().drawBufferManager();
    DispatchResourceOptional result;
    switch (resource.fType) {
        case Type::kReadOnlyStorageBuffer:
        case Type::kStorageBuffer: {
            size_t bufferSize = step->calculateBufferSize(resourceIdx, resource);
            SkASSERT(bufferSize);
            if (resource.fPolicy == ResourcePolicy::kMapped) {
                auto [writer, bufInfo, _] =
                        bufferMgr->getMappedStorageBuffer(bufferSize, /*stride=*/1);
                if (writer) {
                    step->prepareStorageBuffer(resourceIdx, resource, std::move(writer));
                    result = bufInfo;
                }
            } else {
                auto bufInfo = bufferMgr->getStorage(bufferSize,
                                                     resource.fPolicy == ResourcePolicy::kClear
                                                             ? ClearBuffer::kYes
                                                             : ClearBuffer::kNo);
                if (bufInfo) {
                    result = bufInfo;
                }
            }
            break;
        }
        case Type::kIndirectBuffer: {
            SkASSERT(resource.fPolicy != ResourcePolicy::kMapped);

            size_t bufferSize = step->calculateBufferSize(resourceIdx, resource);
            SkASSERT(bufferSize);
            auto bufInfo = bufferMgr->getIndirectStorage(bufferSize,
                                                         resource.fPolicy == ResourcePolicy::kClear
                                                                 ? ClearBuffer::kYes
                                                                 : ClearBuffer::kNo);
            if (bufInfo) {
                result = bufInfo;
            }
            break;
        }
        case Type::kUniformBuffer: {
            SkASSERT(resource.fPolicy == ResourcePolicy::kMapped);

            const auto& resourceReqs = fRecorder->priv().caps()->resourceBindingRequirements();
            UniformManager uboMgr(resourceReqs.fUniformBufferLayout);
            step->prepareUniformBuffer(resourceIdx, resource, &uboMgr);

            auto dataBlock = uboMgr.finish();
            SkASSERT(!dataBlock.empty());

            auto [writer, bufInfo, _] =
                    bufferMgr->getMappedUniformBuffer(dataBlock.size(), /*headroom=*/0);
            if (bufInfo) {
                writer.write(dataBlock.data(), dataBlock.size());
                result = bufInfo;
            }
            break;
        }
        case Type::kWriteOnlyStorageTexture: {
            auto [size, colorType] = step->calculateTextureParameters(resourceIdx, resource);
            SkASSERT(!size.isEmpty());
            SkASSERT(colorType != kUnknown_SkColorType);

            auto textureInfo = fRecorder->priv().caps()->getDefaultStorageTextureInfo(colorType);
            sk_sp<TextureProxy> texture = TextureProxy::Make(
                    fRecorder->priv().caps(), fRecorder->priv().resourceProvider(),
                    size, textureInfo, skgpu::Budgeted::kYes, "DispatchWriteOnlyStorageTexture");
            if (texture) {
                fObj->fTextures.push_back(std::move(texture));
                result = TextureIndex{fObj->fTextures.size() - 1u};
            }
            break;
        }
        case Type::kReadOnlyTexture:
            SK_ABORT("a readonly texture must be externally assigned to a ComputeStep");
            break;
        case Type::kSampledTexture: {
            fObj->fSamplerDescs.push_back(step->calculateSamplerParameters(resourceIdx, resource));
            result = SamplerIndex{fObj->fSamplerDescs.size() - 1u};
            break;
        }
    }
    return result;
}

}  // namespace skgpu::graphite
