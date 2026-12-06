/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-tasks` (ComputeStep, DispatchGroup).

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
#include "src/rust_bridge/gen/skia_rs_graphite_tasks.h"

#include <cstdint>
#include <utility>

namespace {

static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::DataFlow::kPrivate) == 0 &&
              static_cast<uint32_t>(skgpu::graphite::ComputeStep::DataFlow::kShared) == 1);
static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourceType::kUniformBuffer) == 0 &&
              static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourceType::kSampledTexture) == 6);
static_assert(static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourcePolicy::kNone) == 0 &&
              static_cast<uint32_t>(skgpu::graphite::ComputeStep::ResourcePolicy::kMapped) == 2);

inline FfiComputeResourceDesc to_rs(const skgpu::graphite::ComputeStep::ResourceDesc& r) {
    return {static_cast<uint32_t>(r.fType), static_cast<uint32_t>(r.fFlow),
            static_cast<uint32_t>(r.fPolicy), static_cast<int32_t>(r.fSlot)};
}

inline uint32_t slot_kind(const skgpu::graphite::DispatchResourceOptional& v) {
    if (std::holds_alternative<skgpu::graphite::BindBufferInfo>(v)) { return 1; }
    if (std::holds_alternative<skgpu::graphite::TextureIndex>(v)) { return 2; }
    if (std::holds_alternative<skgpu::graphite::SamplerIndex>(v)) { return 3; }
    return 0;
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// ComputeStep
// ============================================================================

ComputeStep::ComputeStep(std::string_view name, WorkgroupSize localDispatchSize,
                         SkSpan<const ResourceDesc> resources,
                         SkSpan<const WorkgroupBufferDesc> workgroupBuffers, Flags baseFlags)
        : fUniqueID(skia_rs_graphite_tasks_compute_step_next_id())
        , fFlags(baseFlags), fName(name)
        , fResources(resources.data(), resources.size())
        , fWorkgroupBuffers(workgroupBuffers.data(), workgroupBuffers.size())
        , fLocalDispatchSize(localDispatchSize) {
#ifdef SK_DEBUG
    skia_private::STArray<16, FfiComputeResourceDesc> rsDescs;
    rsDescs.reserve_exact(fResources.size());
    for (const ResourceDesc& r : fResources) { rsDescs.push_back(to_rs(r)); }
    SkASSERT(skia_rs_graphite_tasks_compute_step_validate_slots(rsDescs.data(), static_cast<size_t>(rsDescs.size())));
#endif
}

void ComputeStep::prepareStorageBuffer(int, const ResourceDesc&, BufferWriter&&) const { SK_ABORT("must override prepareStorageBuffer()"); }
void ComputeStep::prepareUniformBuffer(int, const ResourceDesc&, UniformManager*) const { SK_ABORT("must override prepareUniformBuffer()"); }
std::string ComputeStep::computeSkSL() const { SK_ABORT("must override computeSkSL()"); }
ComputeStep::NativeShaderSource ComputeStep::nativeShaderSource(NativeShaderFormat) const { SK_ABORT("must override nativeShaderSource()"); }
size_t ComputeStep::calculateBufferSize(int, const ResourceDesc&) const { SK_ABORT("must override calculateBufferSize()"); }
std::tuple<SkISize, SkColorType> ComputeStep::calculateTextureParameters(int, const ResourceDesc&) const { SK_ABORT("must override calculateTextureParameters()"); }
SamplerDesc ComputeStep::calculateSamplerParameters(int, const ResourceDesc&) const { SK_ABORT("must override calculateSamplerParameters()"); }
WorkgroupSize ComputeStep::calculateGlobalDispatchSize() const { SK_ABORT("must override calculateGlobalDispatchSize()"); }

// ============================================================================
// DispatchGroup
// ============================================================================

DispatchGroup::~DispatchGroup() = default;

bool DispatchGroup::prepareResources(ResourceProvider* rp) {
    fPipelines.reserve(fPipelines.size() + fPipelineDescs.size());
    for (const ComputePipelineDesc& desc : fPipelineDescs) {
        auto pipeline = rp->findOrCreateComputePipeline(desc);
        if (!pipeline) { SKIA_LOG_W("Failed to create ComputePipeline for dispatch group. Dropping group!"); return false; }
        fPipelines.push_back(std::move(pipeline));
    }
    for (const auto& tex : fTextures) {
        if (!tex->textureInfo().isValid()) { SKIA_LOG_W("Failed to validate bound texture. Dropping dispatch group!"); return false; }
        if (!TextureProxy::InstantiateIfNotLazy(rp, tex.get())) { SKIA_LOG_W("Failed to instantiate bound texture. Dropping dispatch group!"); return false; }
    }
    for (const SamplerDesc& desc : fSamplerDescs) {
        sk_sp<Sampler> sampler = rp->findOrCreateCompatibleSampler(desc);
        if (!sampler) { SKIA_LOG_W("Failed to create sampler. Dropping dispatch group!"); return false; }
        fSamplers.push_back(std::move(sampler));
    }
    fPipelineDescs.clear();
    fSamplerDescs.clear();
    return true;
}

void DispatchGroup::addResourceRefs(CommandBuffer* cb) const {
    for (const auto& p : fPipelines) { cb->trackResource(p); }
    for (const auto& t : fTextures) { cb->trackResource(t->refTexture()); }
}

sk_sp<Task> DispatchGroup::snapChildTask() {
    return fClearList.empty() ? nullptr : ClearBuffersTask::Make(std::move(fClearList));
}

const Texture* DispatchGroup::getTexture(size_t index) const {
    SkASSERT(index < SkToSizeT(fTextures.size()) && fTextures[index] && fTextures[index]->texture());
    return fTextures[index]->texture();
}

const Sampler* DispatchGroup::getSampler(size_t index) const {
    SkASSERT(index < SkToSizeT(fSamplers.size()) && fSamplers[index]);
    return fSamplers[index].get();
}

using Builder = DispatchGroup::Builder;

Builder::Builder(Recorder* recorder) : fObj(new DispatchGroup()), fRecorder(recorder) { SkASSERT(fRecorder); }

bool Builder::appendStep(const ComputeStep* step, std::optional<WorkgroupSize> globalSize) {
    return this->appendStepInternal(step, globalSize ? *globalSize : step->calculateGlobalDispatchSize());
}

bool Builder::appendStepIndirect(const ComputeStep* step, BindBufferInfo indirectBuffer) {
    return this->appendStepInternal(step, indirectBuffer);
}

bool Builder::appendStepInternal(const ComputeStep* step,
                                 const std::variant<WorkgroupSize, BindBufferInfo>& globalSizeOrIndirect) {
    SkASSERT(fObj && step);
    Dispatch dispatch;
    auto resources = step->resources();
    dispatch.fBindings.reserve(resources.size());

    const auto& reqs = fRecorder->priv().caps()->resourceBindingRequirements();
    SkASSERT(!(reqs.fSeparateTextureAndSamplerBinding && reqs.fComputeUsesDistinctIdxRangesForTextures));
    FfiBindingAssigner assigner{reqs.fSeparateTextureAndSamplerBinding,
                                reqs.fComputeUsesDistinctIdxRangesForTextures, 0, 0};

    int nextIndex = 0;
    for (const ComputeStep::ResourceDesc& r : resources) {
        SkASSERT(r.fSlot == -1 || (r.fSlot >= 0 && r.fSlot < kMaxComputeDataFlowSlots));
        const int index = nextIndex++;
        DispatchResourceOptional* slot = (r.fFlow == ComputeStep::DataFlow::kShared)
                ? SK_UNSAFE_TODO(&fOutputTable.fSharedSlots[r.fSlot]) : nullptr;
        uint32_t action = skia_rs_graphite_tasks_dispatch_plan_resource_slot_action(
                to_rs(r), slot ? slot_kind(*slot) : 0);

        DispatchResourceOptional maybeResource;
        switch (action) {
            case 0:
                SkASSERT(r.fType != ComputeStep::ResourceType::kReadOnlyTexture &&
                         r.fType != ComputeStep::ResourceType::kSampledTexture);
                maybeResource = this->allocateResource(step, r, index);
                break;
            case 1:
                SkASSERT(slot && r.fType != ComputeStep::ResourceType::kReadOnlyTexture &&
                         r.fType != ComputeStep::ResourceType::kSampledTexture);
                maybeResource = this->allocateResource(step, r, index);
                *slot = maybeResource;
                break;
            case 2:
            case 3:
                SkASSERT(slot);
#ifdef SK_DEBUG
                if (const TextureIndex* texIdx = std::get_if<TextureIndex>(slot);
                    texIdx && r.fType == ComputeStep::ResourceType::kWriteOnlyStorageTexture) {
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
                    auto samplerRes = this->allocateResource(step, r, index);
                    const SamplerIndex* sIdx = std::get_if<SamplerIndex>(&samplerRes);
                    SkASSERT(sIdx);
                    dispatch.fBindings.push_back({static_cast<BindingIndex>(
                            skia_rs_graphite_tasks_dispatch_assigner_next_sampler(&assigner)), *sIdx});
                }
                break;
            default: SkUNREACHABLE;
        }

        if (const BindBufferInfo* buf = std::get_if<BindBufferInfo>(&maybeResource)) {
            dispatch.fBindings.push_back({skia_rs_graphite_tasks_dispatch_assigner_next_buffer(&assigner), *buf});
        } else if (const TextureIndex* tex = std::get_if<TextureIndex>(&maybeResource)) {
            dispatch.fBindings.push_back({skia_rs_graphite_tasks_dispatch_assigner_next_texture(&assigner), *tex});
        } else {
            SKIA_LOG_W("Failed to allocate resource for compute dispatch");
            return false;
        }
    }

    if (auto wg = step->workgroupBuffers(); !wg.empty()) {
        dispatch.fWorkgroupBuffers.push_back_n(wg.size(), wg.data());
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
    SkASSERT(fObj && buffer && buffer.fSize);
    SK_UNSAFE_TODO(fOutputTable.fSharedSlots[slot]) = buffer;
    if (cleared == ClearBuffer::kYes) { fObj->fClearList.push_back(buffer); }
}

void Builder::assignSharedTexture(sk_sp<TextureProxy> texture, unsigned int slot) {
    SkASSERT(fObj && texture);
    fObj->fTextures.push_back(std::move(texture));
    SK_UNSAFE_TODO(fOutputTable.fSharedSlots[slot]) = TextureIndex{fObj->fTextures.size() - 1u};
}

std::unique_ptr<DispatchGroup> Builder::finalize() {
    auto obj = std::move(fObj);
    fOutputTable.reset();
    return obj;
}

#if defined(GPU_TEST_UTILS)
void Builder::reset() { fOutputTable.reset(); fObj.reset(new DispatchGroup); }
#endif

BindBufferInfo Builder::getSharedBufferResource(unsigned int slot) const {
    SkASSERT(fObj);
    const auto* v = std::get_if<BindBufferInfo>(SK_UNSAFE_TODO(&fOutputTable.fSharedSlots[slot]));
    return v ? *v : BindBufferInfo{};
}

sk_sp<TextureProxy> Builder::getSharedTextureResource(unsigned int slot) const {
    SkASSERT(fObj);
    const auto* idx = std::get_if<TextureIndex>(SK_UNSAFE_TODO(&fOutputTable.fSharedSlots[slot]));
    if (!idx) { return nullptr; }
    SkASSERT(idx->fValue < SkToSizeT(fObj->fTextures.size()));
    return fObj->fTextures[idx->fValue];
}

DispatchResourceOptional Builder::allocateResource(const ComputeStep* step,
                                                   const ComputeStep::ResourceDesc& resource, int resourceIdx) {
    SkASSERT(step && fObj);
    using Type = ComputeStep::ResourceType;
    using Policy = ComputeStep::ResourcePolicy;
    DrawBufferManager* bufferMgr = fRecorder->priv().drawBufferManager();
    DispatchResourceOptional result;
    const ClearBuffer clear = (resource.fPolicy == Policy::kClear) ? ClearBuffer::kYes : ClearBuffer::kNo;

    switch (resource.fType) {
        case Type::kReadOnlyStorageBuffer:
        case Type::kStorageBuffer: {
            size_t sz = step->calculateBufferSize(resourceIdx, resource);
            SkASSERT(sz);
            if (resource.fPolicy == Policy::kMapped) {
                if (auto [w, buf, _] = bufferMgr->getMappedStorageBuffer(sz, 1); w) {
                    step->prepareStorageBuffer(resourceIdx, resource, std::move(w));
                    result = buf;
                }
            } else if (auto buf = bufferMgr->getStorage(sz, clear); buf) {
                result = buf;
            }
            break;
        }
        case Type::kIndirectBuffer: {
            SkASSERT(resource.fPolicy != Policy::kMapped);
            size_t sz = step->calculateBufferSize(resourceIdx, resource);
            SkASSERT(sz);
            if (auto buf = bufferMgr->getIndirectStorage(sz, clear); buf) { result = buf; }
            break;
        }
        case Type::kUniformBuffer: {
            SkASSERT(resource.fPolicy == Policy::kMapped);
            UniformManager uboMgr(fRecorder->priv().caps()->resourceBindingRequirements().fUniformBufferLayout);
            step->prepareUniformBuffer(resourceIdx, resource, &uboMgr);
            auto data = uboMgr.finish();
            SkASSERT(!data.empty());
            if (auto [w, buf, _] = bufferMgr->getMappedUniformBuffer(data.size(), 0); buf) {
                w.write(data.data(), data.size());
                result = buf;
            }
            break;
        }
        case Type::kWriteOnlyStorageTexture: {
            auto [size, colorType] = step->calculateTextureParameters(resourceIdx, resource);
            SkASSERT(!size.isEmpty() && colorType != kUnknown_SkColorType);
            auto info = fRecorder->priv().caps()->getDefaultStorageTextureInfo(colorType);
            if (sk_sp<TextureProxy> tex = TextureProxy::Make(
                        fRecorder->priv().caps(), fRecorder->priv().resourceProvider(),
                        size, info, skgpu::Budgeted::kYes, "DispatchWriteOnlyStorageTexture")) {
                fObj->fTextures.push_back(std::move(tex));
                result = TextureIndex{fObj->fTextures.size() - 1u};
            }
            break;
        }
        case Type::kReadOnlyTexture:
            SK_ABORT("a readonly texture must be externally assigned to a ComputeStep");
            break;
        case Type::kSampledTexture:
            fObj->fSamplerDescs.push_back(step->calculateSamplerParameters(resourceIdx, resource));
            result = SamplerIndex{fObj->fSamplerDescs.size() - 1u};
            break;
    }
    return result;
}

}  // namespace skgpu::graphite
