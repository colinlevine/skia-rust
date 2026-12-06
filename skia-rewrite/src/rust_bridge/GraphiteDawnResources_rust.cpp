/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (Graphite Dawn Resources):
// Replaces `DawnBuffer.cpp`, `DawnTexture.cpp`, `DawnSampler.cpp`,
// `DawnSharedContext.cpp`, `DawnResourceProvider.cpp`.

#include "include/core/SkSamplingOptions.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/dawn/DawnBackendContext.h"
#include "include/gpu/graphite/dawn/DawnGraphiteTypes.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkLog.h"
#include "src/core/SkTHash.h"
#include "src/gpu/graphite/ComputePipeline.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Sampler.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/dawn/DawnBuffer.h"
#include "src/gpu/graphite/dawn/DawnCaps.h"
#include "src/gpu/graphite/dawn/DawnCommandBuffer.h"
#include "src/gpu/graphite/dawn/DawnComputePipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphicsPipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphiteUtils.h"
#include "src/gpu/graphite/dawn/DawnResourceProvider.h"
#include "src/gpu/graphite/dawn/DawnSampler.h"
#include "src/gpu/graphite/dawn/DawnSharedContext.h"
#include "src/gpu/graphite/dawn/DawnTexture.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/rust_bridge/gen/skia_rs_graphite_dawn.h"

#include "webgpu/webgpu_cpp.h"  // NO_G3_REWRITE

#include <chrono>
#include <cstdint>
#include <string>

namespace {

DawnTextureInfoData to_rs_tex_info(const skgpu::graphite::DawnTextureInfo& info) {
    DawnTextureInfoData out{};
    out.sample_count = static_cast<uint8_t>(info.fSampleCount);
    out.mipmapped = info.fMipmapped == skgpu::Mipmapped::kYes ? 1 : 0;
    out.format = static_cast<uint32_t>(info.fFormat);
    out.view_format = static_cast<uint32_t>(info.fViewFormat);
    out.usage = static_cast<uint64_t>(info.fUsage);
    out.aspect = static_cast<uint32_t>(info.fAspect);
    out.slice = info.fSlice;
#if !defined(__EMSCRIPTEN__)
    const auto& y = info.fYcbcrVkDescriptor;
    out.ycbcr = YcbcrVkDescriptor{
            y.vkFormat,
            y.vkYCbCrModel,
            y.vkYCbCrRange,
            y.vkComponentSwizzleRed,
            y.vkComponentSwizzleGreen,
            y.vkComponentSwizzleBlue,
            y.vkComponentSwizzleAlpha,
            y.vkXChromaOffset,
            y.vkYChromaOffset,
            static_cast<uint32_t>(y.vkChromaFilter),
            static_cast<uint32_t>(y.forceExplicitReconstruction),
            y.externalFormat,
    };
#endif
    return out;
}

uint64_t steady_tp_to_ns(skgpu::StdSteadyClock::time_point tp) {
    return static_cast<uint64_t>(
            std::chrono::duration_cast<std::chrono::nanoseconds>(tp.time_since_epoch()).count());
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
// 1. DawnBuffer
// ============================================================================

sk_sp<DawnBuffer> DawnBuffer::Make(const DawnSharedContext* sharedContext,
                                   size_t size,
                                   BufferType type,
                                   AccessPattern accessPattern,
                                   std::string_view label) {
    void* mappedPtr = nullptr;
    void* raw = skia_rs_graphite_dawn_create_buffer(
            sharedContext->device().Get(),
            size,
            static_cast<int32_t>(type),
            static_cast<uint8_t>(accessPattern),
            sharedContext->caps()->drawBufferCanBeMapped() ? 1 : 0,
            &mappedPtr);
    if (!raw) {
        return {};
    }
    return sk_sp<DawnBuffer>(new DawnBuffer(sharedContext,
                                            size,
                                            wgpu::Buffer::Acquire(static_cast<WGPUBuffer>(raw)),
                                            mappedPtr,
                                            label));
}

DawnBuffer::DawnBuffer(const DawnSharedContext* sharedContext,
                       size_t size,
                       wgpu::Buffer buffer,
                       void* mappedAtCreationPtr,
                       std::string_view label)
        : Buffer(sharedContext,
                 size,
                 Protected::kNo,
                 label,
                 /*reusableRequiresPurgeable=*/buffer.GetUsage() & wgpu::BufferUsage::MapWrite,
                 /*requiresPrepareForReturnToCache=*/
                 buffer.GetUsage() & wgpu::BufferUsage::MapWrite)
        , fBuffer(std::move(buffer)) {
    fMapPtr = mappedAtCreationPtr;
    this->synchronizeBackendLabel();
}

bool DawnBuffer::prepareForReturnToCache(Resource::TakeRefFunc takeRef, void* takeRefCtx) {
    SkASSERT(fBuffer.GetUsage() & wgpu::BufferUsage::MapWrite);
    if (this->isMapped()) {
        return false;
    }
    takeRef(takeRefCtx);
    this->asyncMap(
            [](void* ctx, skgpu::CallbackResult result) {
                sk_sp<DawnBuffer> buffer(static_cast<DawnBuffer*>(ctx));
                if (result != skgpu::CallbackResult::kSuccess) {
                    buffer->setDeleteASAP();
                }
            },
            this);
    return true;
}

void DawnBuffer::onAsyncMap(GpuFinishedProc proc, GpuFinishedContext ctx) {
    SkASSERT(this->sharedContext()->caps()->bufferMapsAreAsync());
    if (proc) {
        SKGPU_ASSERT_SINGLE_OWNER(&fSingleAsyncMapCallbacksOwner)
        if (this->isMapped()) {
            proc(ctx, CallbackResult::kSuccess);
            return;
        }
        fAsyncMapCallbacks.emplace_back(proc, ctx);
    }
    if (this->isUnmappable()) {
        return;
    }
    SkASSERT(fBuffer);
    SkASSERT((fBuffer.GetUsage() & wgpu::BufferUsage::MapRead) ||
             (fBuffer.GetUsage() & wgpu::BufferUsage::MapWrite));
    SkASSERT(fBuffer.GetMapState() == wgpu::BufferMapState::Unmapped);

    wgpu::MapMode mode = static_cast<wgpu::MapMode>(
            skia_rs_graphite_dawn_buffer_async_map_mode(static_cast<uint64_t>(fBuffer.GetUsage())));
    auto buffer = sk_ref_sp(this);
    fBuffer.MapAsync(mode,
                     0,
                     fBuffer.GetSize(),
                     wgpu::CallbackMode::AllowSpontaneous,
                     [buffer](wgpu::MapAsyncStatus s, wgpu::StringView m) {
                         buffer->mapCallback(s, m);
                     });
}

void DawnBuffer::onMap() {
    SKIA_LOG_W("Synchronous buffer mapping not supported in Dawn. Failing map request.");
}

void DawnBuffer::onUnmap() {
    SkASSERT(fBuffer);
    SkASSERT(this->isUnmappable());
    fMapPtr = nullptr;
    fBuffer.Unmap();
}

template <typename StatusT, typename MessageT>
void DawnBuffer::mapCallback(StatusT status, MessageT message) {
    SKGPU_ASSERT_SINGLE_OWNER(&fSingleAsyncMapCallbacksOwner)
    uint32_t rawStatus = static_cast<uint32_t>(status);
    if (skia_rs_graphite_dawn_is_buffer_map_succeeded(rawStatus)) {
        if (this->fBuffer.GetUsage() & wgpu::BufferUsage::MapWrite) {
            this->fMapPtr = this->fBuffer.GetMappedRange();
        } else {
            this->fMapPtr = const_cast<void*>(this->fBuffer.GetConstMappedRange());
        }
    } else {
        char statusBuf[64]{};
        size_t n = skia_rs_graphite_dawn_buffer_map_error_name(
                rawStatus, reinterpret_cast<uint8_t*>(statusBuf), sizeof(statusBuf) - 1);
        statusBuf[n < sizeof(statusBuf) ? n : sizeof(statusBuf) - 1] = '\0';
        SKIA_LOG(SkLogPriority::kError,
                 "Buffer async map failed with status %s, message '%.*s'.",
                 statusBuf,
                 static_cast<int>(message.length),
                 message.data);
        for (auto& cb : this->fAsyncMapCallbacks) {
            cb.setFailureResult();
        }
    }
    this->fAsyncMapCallbacks.clear();
}

bool DawnBuffer::isUnmappable() const {
    return skia_rs_graphite_dawn_is_buffer_unmappable(
                   static_cast<uint32_t>(fBuffer.GetMapState())) != 0;
}

void DawnBuffer::freeGpuData() {
    if (fBuffer) {
        fBuffer.Destroy();
        fBuffer = nullptr;
    }
}

void DawnBuffer::setBackendLabel(char const* label) {
    SkASSERT(label);
    if (sharedContext()->caps()->setBackendLabels()) {
        fBuffer.SetLabel(label);
    }
}

const wgpu::BindGroup* DawnBuffer::getCachedSingleBufferBindGroup(size_t bindingSize) const {
    for (auto& cachedGroup : fCachedSingleBufferBindGroups) {
        if (cachedGroup.first == bindingSize) {
            return &cachedGroup.second;
        }
    }
    return nullptr;
}

void DawnBuffer::addCachedSingleBufferBindGroup(wgpu::BindGroup bindGroup,
                                                size_t bindingSize) const {
    fCachedSingleBufferBindGroups.push_back({bindingSize, bindGroup});
}

// ============================================================================
// 2. DawnTexture
// ============================================================================

wgpu::Texture DawnTexture::MakeDawnTexture(const DawnSharedContext* sharedContext,
                                           SkISize dimensions,
                                           const TextureInfo& info) {
    const auto* caps = sharedContext->dawnCaps();
    DawnTextureInfoData rsInfo = to_rs_tex_info(TextureInfoPriv::Get<DawnTextureInfo>(info));
    uint8_t tooLarge = 0;
    void* raw = skia_rs_graphite_dawn_create_texture(
            sharedContext->device().Get(),
            dimensions.width(),
            dimensions.height(),
            caps->maxTextureSize(),
            &rsInfo,
            caps->isTexturable(info, /*allowMSAA=*/true) ? 1 : 0,
            caps->isReadable(info, /*allowMSAA=*/true) ? 1 : 0,
            caps->isRenderable(info) ? 1 : 0,
            caps->isStorage(info) ? 1 : 0,
            &tooLarge);
    if (!raw) {
        if (tooLarge) {
            SKIA_LOG_E("Texture creation failure: dimensions %d x %d too large.",
                       dimensions.width(),
                       dimensions.height());
        }
        return {};
    }
    return wgpu::Texture::Acquire(static_cast<WGPUTexture>(raw));
}

DawnTexture::DawnTexture(const DawnSharedContext* sharedContext,
                         SkISize dimensions,
                         const TextureInfo& info,
                         wgpu::Texture texture,
                         wgpu::TextureView sampleTextureView,
                         wgpu::TextureView renderTextureView,
                         Ownership ownership,
                         std::string_view label)
        : Texture(sharedContext,
                  dimensions,
                  info,
                  /*isTransient=*/
                  skia_rs_graphite_dawn_has_transient_usage(
                          static_cast<uint64_t>(TextureInfoPriv::Get<DawnTextureInfo>(info).fUsage)) != 0,
                  /*mutableState=*/nullptr,
                  ownership,
                  label)
        , fTexture(std::move(texture))
        , fSampleTextureView(std::move(sampleTextureView))
        , fRenderTextureView(std::move(renderTextureView)) {
    this->synchronizeBackendLabel();
}

std::pair<wgpu::TextureView, wgpu::TextureView> DawnTexture::CreateTextureViews(
        const wgpu::Texture& texture, const TextureInfo& info) {
    DawnTextureInfoData rsInfo = to_rs_tex_info(TextureInfoPriv::Get<DawnTextureInfo>(info));
    void* rawSample = nullptr;
    void* rawRender = nullptr;
    skia_rs_graphite_dawn_create_texture_views(texture.Get(), &rsInfo, &rawSample, &rawRender);
    wgpu::TextureView sampleView =
            wgpu::TextureView::Acquire(static_cast<WGPUTextureView>(rawSample));
    wgpu::TextureView renderView =
            rawRender ? wgpu::TextureView::Acquire(static_cast<WGPUTextureView>(rawRender))
                      : sampleView;
    return {std::move(sampleView), std::move(renderView)};
}

sk_sp<Texture> DawnTexture::Make(const DawnSharedContext* sharedContext,
                                 SkISize dimensions,
                                 const TextureInfo& info,
                                 std::string_view label) {
    auto texture = MakeDawnTexture(sharedContext, dimensions, info);
    if (!texture) {
        return {};
    }
    auto [sampleView, renderView] = CreateTextureViews(texture, info);
    return sk_sp<Texture>(new DawnTexture(sharedContext,
                                          dimensions,
                                          info,
                                          std::move(texture),
                                          std::move(sampleView),
                                          std::move(renderView),
                                          Ownership::kOwned,
                                          label));
}

sk_sp<Texture> DawnTexture::MakeWrapped(const DawnSharedContext* sharedContext,
                                        SkISize dimensions,
                                        const TextureInfo& info,
                                        wgpu::Texture texture,
                                        std::string_view label) {
    if (!texture) {
        SKIA_LOG_E("No valid texture passed into MakeWrapped\n");
        return {};
    }
    auto [sampleView, renderView] = CreateTextureViews(texture, info);
    return sk_sp<Texture>(new DawnTexture(sharedContext,
                                          dimensions,
                                          info,
                                          std::move(texture),
                                          std::move(sampleView),
                                          std::move(renderView),
                                          Ownership::kWrapped,
                                          label));
}

sk_sp<Texture> DawnTexture::MakeWrapped(const DawnSharedContext* sharedContext,
                                        SkISize dimensions,
                                        const TextureInfo& info,
                                        const wgpu::TextureView& textureView,
                                        std::string_view label) {
    if (!textureView) {
        SKIA_LOG_E("No valid texture view passed into MakeWrapped\n");
        return {};
    }
    return sk_sp<Texture>(new DawnTexture(sharedContext,
                                          dimensions,
                                          info,
                                          /*texture=*/nullptr,
                                          textureView,
                                          textureView,
                                          Ownership::kWrapped,
                                          label));
}

void DawnTexture::freeGpuData() {
    if (this->ownership() != Ownership::kWrapped && fTexture) {
        fTexture.Destroy();
    }
    fTexture = nullptr;
    fSampleTextureView = nullptr;
    fRenderTextureView = nullptr;
}

void DawnTexture::setBackendLabel(char const* label) {
    if (!sharedContext()->caps()->setBackendLabels()) {
        return;
    }
    SkASSERT(label);
    SkASSERT(fSampleTextureView);
    SkASSERT(fRenderTextureView);
    skia_rs_graphite_dawn_set_texture_labels(
            fTexture ? fTexture.Get() : nullptr,
            fSampleTextureView.Get(),
            fRenderTextureView.Get(),
            reinterpret_cast<const uint8_t*>(label),
            std::char_traits<char>::length(label));
}

const wgpu::BindGroup* DawnTexture::getCachedSingleTextureBindGroup(const Sampler* sampler) const {
    SkASSERT(sampler);
    for (auto& cachedGroup : fCachedSingleTextureBindGroups) {
        if (cachedGroup.first->uniqueID() == sampler->uniqueID()) {
            return &cachedGroup.second;
        }
    }
    return nullptr;
}

void DawnTexture::addCachedSingleTextureBindGroup(wgpu::BindGroup bindGroup,
                                                  const Sampler* sampler) const {
    SkASSERT(sampler);
    fCachedSingleTextureBindGroups.push_back({sampler, bindGroup});
}

// ============================================================================
// 3. DawnSampler
// ============================================================================

DawnSampler::DawnSampler(const DawnSharedContext* sharedContext,
                         SamplerDesc samplerDesc,
                         wgpu::Sampler sampler)
        : Sampler(sharedContext), fSampler(std::move(sampler)), fSamplerDesc(samplerDesc) {}

sk_sp<DawnSampler> DawnSampler::Make(const DawnSharedContext* sharedContext,
                                     SamplerDesc samplerDesc) {
    const SkSamplingOptions& samplingOptions = samplerDesc.samplingOptions();
    ImmutableSamplerInfoData immInfo{};
    if (samplerDesc.isImmutable()) {
        ImmutableSamplerInfo info = samplerDesc.immutableSamplerInfo();
        immInfo = {info.fNonFormatYcbcrConversionInfo, info.fFormat};
    }
    void* raw = skia_rs_graphite_dawn_create_sampler(
            sharedContext->device().Get(),
            static_cast<uint32_t>(samplerDesc.tileModeX()),
            static_cast<uint32_t>(samplerDesc.tileModeY()),
            static_cast<uint32_t>(samplingOptions.filter),
            static_cast<uint32_t>(samplingOptions.mipmap),
            samplerDesc.isImmutable() ? 1 : 0,
            immInfo,
            sharedContext->caps()->setBackendLabels() ? 1 : 0);
    if (!raw) {
        return {};
    }
    return sk_sp<DawnSampler>(new DawnSampler(
            sharedContext, samplerDesc, wgpu::Sampler::Acquire(static_cast<WGPUSampler>(raw))));
}

void DawnSampler::freeGpuData() { fSampler = nullptr; }

// ============================================================================
// 4. DawnSharedContext
// ============================================================================

sk_sp<SharedContext> DawnSharedContext::Make(const DawnBackendContext& backendContext,
                                             const ContextOptions& options) {
    if (!backendContext.fDevice || !backendContext.fQueue) {
        return {};
    }
    void* rawNoop = skia_rs_graphite_dawn_create_noop_fragment(backendContext.fDevice.Get());
    if (!rawNoop) {
        return {};
    }
    auto noopFragment = wgpu::ShaderModule::Acquire(static_cast<WGPUShaderModule>(rawNoop));
    auto caps = std::make_unique<const DawnCaps>(backendContext, options);
    return sk_sp<SharedContext>(new DawnSharedContext(backendContext,
                                                      std::move(caps),
                                                      std::move(noopFragment),
                                                      options.fExecutor,
                                                      options.fUserDefinedKnownRuntimeEffects));
}

DawnSharedContext::DawnSharedContext(const DawnBackendContext& backendContext,
                                     std::unique_ptr<const DawnCaps> caps,
                                     wgpu::ShaderModule noopFragment,
                                     ExecutorType* executor,
                                     SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects)
        : SharedContext(std::move(caps),
                        BackendApi::kDawn,
                        executor,
                        userDefinedKnownRuntimeEffects)
        , fInstance(backendContext.fInstance)
        , fDevice(backendContext.fDevice)
        , fQueue(backendContext.fQueue)
        , fTick(backendContext.fTick)
        , fNoopFragment(std::move(noopFragment)) {
    fThreadSafeResourceProvider = std::make_unique<DawnThreadSafeResourceProvider>(
            this->makeResourceProvider(&fSingleOwner, SK_InvalidGenID, kThreadedSafeResourceBudget));
    this->createUniformBuffersBindGroupLayout();
    this->createSingleTextureSamplerBindGroupLayout();
}

DawnSharedContext::~DawnSharedContext() {
    fThreadSafeResourceProvider.reset();
    this->globalCache()->deleteResources();
}

DawnThreadSafeResourceProvider* DawnSharedContext::threadSafeResourceProvider() const {
    return static_cast<DawnThreadSafeResourceProvider*>(fThreadSafeResourceProvider.get());
}

std::unique_ptr<ResourceProvider> DawnSharedContext::makeResourceProvider(
        SingleOwner* singleOwner, uint32_t recorderID, size_t resourceBudget) {
    return std::unique_ptr<ResourceProvider>(
            new DawnResourceProvider(this, singleOwner, recorderID, resourceBudget));
}

void DawnSharedContext::deviceTick(Context* context) {
#if !defined(__EMSCRIPTEN__)
    this->device().Tick();
#endif
    context->checkAsyncWorkCompletion();
}

void DawnSharedContext::createUniformBuffersBindGroupLayout() {
    void* rawBgls[4]{};
    skia_rs_graphite_dawn_create_uniform_bgls(
            this->device().Get(),
            this->caps()->storageBufferSupport() ? 1 : 0,
            this->caps()->setBackendLabels() ? 1 : 0,
            rawBgls);
    for (size_t i = 0; i < 4; ++i) {
        fUniformBuffersBindGroupLayouts[i] =
                wgpu::BindGroupLayout::Acquire(static_cast<WGPUBindGroupLayout>(rawBgls[i]));
    }
}

void DawnSharedContext::createSingleTextureSamplerBindGroupLayout() {
    void* raw = skia_rs_graphite_dawn_create_single_tex_sampler_bgl(
            this->device().Get(), this->caps()->setBackendLabels() ? 1 : 0);
    fSingleTextureSamplerBindGroupLayout =
            wgpu::BindGroupLayout::Acquire(static_cast<WGPUBindGroupLayout>(raw));
}

sk_sp<GraphicsPipeline> DawnSharedContext::createGraphicsPipeline(
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    return DawnGraphicsPipeline::Make(this,
                                      runtimeDict,
                                      pipelineKey,
                                      pipelineDesc,
                                      renderPassDesc,
                                      pipelineCreationFlags,
                                      compilationID);
}

// ============================================================================
// 5. DawnResourceProvider
// ============================================================================

class DawnResourceProvider::IntrinsicConstantsManager {
public:
    explicit IntrinsicConstantsManager(DawnResourceProvider* resourceProvider)
            : fResourceProvider(resourceProvider)
            , fTracker(skia_rs_graphite_dawn_intrinsic_tracker_new()) {}

    ~IntrinsicConstantsManager() {
        this->dropIds([this](uint64_t* buf, size_t cap) {
            return skia_rs_graphite_dawn_intrinsic_tracker_clear_all(fTracker, buf, cap);
        });
        skia_rs_graphite_dawn_intrinsic_tracker_destroy(fTracker);
    }

    BindBufferInfo add(DawnCommandBuffer* cb, UniformDataBlock intrinsicValues) {
        const Caps* caps = fResourceProvider->dawnSharedContext()->caps();
        uint64_t nowNs = steady_tp_to_ns(skgpu::StdSteadyClock::now());
        IntrinsicLookupResult res{};
        skia_rs_graphite_dawn_intrinsic_tracker_lookup_or_prepare(
                fTracker,
                reinterpret_cast<const uint8_t*>(intrinsicValues.data()),
                intrinsicValues.size(),
                caps->requiredUniformBufferAlignment(),
                nowNs,
                &res);

        if (res.action == 0) {
            sk_sp<DawnBuffer>* found = fBuffers.find(res.buffer_id);
            SkASSERT(found && *found);
            cb->trackResource(*found);
            return {found->get(), res.offset, res.size};
        }

        SkASSERT(!cb->hasActivePassEncoder());
        sk_sp<DawnBuffer> targetBuffer;
        uint32_t offset = res.offset;
        if (res.action == 2) {
            targetBuffer = fResourceProvider->findOrCreateDawnBuffer(res.new_buffer_size,
                                                                     BufferType::kUniform,
                                                                     AccessPattern::kGpuOnly,
                                                                     "IntrinsicConstantBuffer");
            if (!targetBuffer) {
                return {};
            }
            uint64_t newId = skia_rs_graphite_dawn_intrinsic_tracker_commit_new(
                    fTracker,
                    reinterpret_cast<const uint8_t*>(intrinsicValues.data()),
                    intrinsicValues.size(),
                    nowNs);
            fBuffers.set(newId, targetBuffer);
            offset = 0;
        } else {
            sk_sp<DawnBuffer>* found = fBuffers.find(res.buffer_id);
            SkASSERT(found && *found);
            targetBuffer = *found;
        }

        fResourceProvider->dawnSharedContext()->queue().WriteBuffer(
                targetBuffer->dawnBuffer(), offset, intrinsicValues.data(), intrinsicValues.size());
        cb->trackResource(targetBuffer);
        return {targetBuffer.get(), offset, res.size};
    }

    void purgeResourcesNotUsedSince(StdSteadyClock::time_point purgeTime,
                                    std::optional<StdSteadyClock::time_point> quitPurgingTime) {
        uint64_t purgeNs = steady_tp_to_ns(purgeTime);
        uint64_t quitNs = quitPurgingTime.has_value() ? steady_tp_to_ns(*quitPurgingTime) : 0;
        uint64_t nowNs = steady_tp_to_ns(skgpu::StdSteadyClock::now());
        this->dropIds([&](uint64_t* buf, size_t cap) {
            return skia_rs_graphite_dawn_intrinsic_tracker_purge(
                    fTracker, purgeNs, quitPurgingTime.has_value() ? 1 : 0, quitNs, nowNs, buf, cap);
        });
    }

    void releasePendingIntrinsicBuffers() {
        this->dropIds([this](uint64_t* buf, size_t cap) {
            return skia_rs_graphite_dawn_intrinsic_tracker_release_pending(fTracker, buf, cap);
        });
    }

    void freeGpuResources() {
        this->purgeResourcesNotUsedSince(skgpu::StdSteadyClock::now(), std::nullopt);
    }

private:
    template <typename Fn>
    void dropIds(Fn&& fn) {
        uint64_t stackBuf[32];
        size_t n = fn(stackBuf, std::size(stackBuf));
        size_t limit = n < std::size(stackBuf) ? n : std::size(stackBuf);
        for (size_t i = 0; i < limit; ++i) {
            fBuffers.remove(stackBuf[i]);
        }
    }

    const raw_ptr<DawnResourceProvider> fResourceProvider;
    IntrinsicConstantsTracker* fTracker;
    skia_private::THashMap<uint64_t, sk_sp<DawnBuffer>> fBuffers;
};

DawnResourceProvider::BlitWithDrawEncoder::BlitWithDrawEncoder(wgpu::RenderPipeline pipeline,
                                                               bool srcIsMSAA)
        : fPipeline(std::move(pipeline)), fSrcIsMSAA(srcIsMSAA) {}

void DawnResourceProvider::BlitWithDrawEncoder::EncodeBlit(
        const wgpu::Device& device,
        const wgpu::RenderPassEncoder& renderEncoder,
        const wgpu::TextureView& srcTextureView,
        const SkIPoint& srcOffset,
        const SkIRect& dstBounds) {
    SkASSERT(fPipeline);
    skia_rs_graphite_dawn_encode_blit(device.Get(),
                                      renderEncoder.Get(),
                                      fPipeline.Get(),
                                      srcTextureView.Get(),
                                      fSrcIsMSAA ? 1 : 0,
                                      srcOffset.x(),
                                      srcOffset.y(),
                                      dstBounds.left(),
                                      dstBounds.top(),
                                      dstBounds.right(),
                                      dstBounds.bottom());
}

DawnResourceProvider::DawnResourceProvider(SharedContext* sharedContext,
                                           SingleOwner* singleOwner,
                                           uint32_t recorderID,
                                           size_t resourceBudget)
        : ResourceProvider(sharedContext, singleOwner, recorderID, resourceBudget)
        , fSingleOwner(singleOwner) {
    fIntrinsicConstantsManager = std::make_unique<IntrinsicConstantsManager>(this);
    (void)fSingleOwner;
}

DawnResourceProvider::~DawnResourceProvider() = default;

DawnResourceProvider::BlitWithDrawEncoder DawnResourceProvider::findOrCreateBlitWithDrawEncoder(
        const RenderPassDesc& renderPassDesc, SampleCount srcSampleCount) {
    SkASSERT(srcSampleCount == SampleCount::k1 || srcSampleCount == SampleCount::k4);
    const bool srcIsMSAA = srcSampleCount > SampleCount::k1;
    const uint32_t pipelineKey =
            this->dawnSharedContext()->dawnCaps()->getRenderPassDescKeyForPipeline(
                    renderPassDesc, srcIsMSAA);
    wgpu::RenderPipeline pipeline = fBlitWithDrawPipelines[pipelineKey];
    if (!pipeline) {
        auto* sc = this->dawnSharedContext();
        void* raw = skia_rs_graphite_dawn_create_blit_pipeline(
                sc->instance().Get(),
                sc->device().Get(),
                static_cast<uint8_t>(srcSampleCount),
                static_cast<uint32_t>(
                        TextureFormatToDawnFormat(renderPassDesc.fColorAttachment.fFormat)),
                static_cast<uint32_t>(
                        TextureFormatToDawnFormat(renderPassDesc.fDepthStencilAttachment.fFormat)),
                static_cast<uint8_t>(renderPassDesc.fColorAttachment.fSampleCount),
                sc->dawnCaps()->allowScopedErrorChecks() ? 1 : 0,
                &dawn_log_err_cb,
                nullptr);
        if (raw) {
            pipeline = wgpu::RenderPipeline::Acquire(static_cast<WGPURenderPipeline>(raw));
            fBlitWithDrawPipelines.set(pipelineKey, pipeline);
        }
    }
    return BlitWithDrawEncoder(std::move(pipeline), srcIsMSAA);
}

sk_sp<Texture> DawnResourceProvider::onCreateWrappedTexture(const BackendTexture& texture,
                                                            std::string_view label) {
    wgpu::Texture dawnTexture = BackendTextures::GetDawnTexturePtr(texture);
    wgpu::TextureView dawnTextureView = BackendTextures::GetDawnTextureViewPtr(texture);
    SkASSERT(!dawnTexture || !dawnTextureView);
    if (!dawnTexture && !dawnTextureView) {
        return {};
    }
    if (dawnTexture) {
        return DawnTexture::MakeWrapped(this->dawnSharedContext(),
                                        texture.dimensions(),
                                        texture.info(),
                                        std::move(dawnTexture),
                                        label);
    }
    return DawnTexture::MakeWrapped(this->dawnSharedContext(),
                                    texture.dimensions(),
                                    texture.info(),
                                    std::move(dawnTextureView),
                                    label);
}

sk_sp<DawnTexture> DawnResourceProvider::findOrCreateDiscardableMSAALoadTexture(
        SkISize dimensions, const TextureInfo& msaaInfo) {
    SkASSERT(msaaInfo.isValid());
    const DawnTextureInfo& msaaDawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(msaaInfo);
    DawnTextureInfoData rsIn = to_rs_tex_info(msaaDawnInfo), rsOut{};
    skia_rs_graphite_dawn_derive_discardable_msaa_load_info(&rsIn, &rsOut);

    DawnTextureInfo loadInfo = msaaDawnInfo;
    loadInfo.fSampleCount = static_cast<SampleCount>(rsOut.sample_count);
    loadInfo.fUsage = static_cast<wgpu::TextureUsage>(rsOut.usage);
    auto texture = this->findOrCreateShareableTexture(
            dimensions, TextureInfos::MakeDawn(loadInfo), "DiscardableLoadMSAATexture");
    return sk_sp<DawnTexture>(static_cast<DawnTexture*>(texture.release()));
}

sk_sp<ComputePipeline> DawnResourceProvider::createComputePipeline(const ComputePipelineDesc& desc) {
    return DawnComputePipeline::Make(this->dawnSharedContext(), desc);
}

sk_sp<Texture> DawnResourceProvider::createTexture(SkISize dimensions,
                                                   const TextureInfo& info,
                                                   std::string_view label) {
    return DawnTexture::Make(this->dawnSharedContext(), dimensions, info, label);
}

sk_sp<Buffer> DawnResourceProvider::createBuffer(size_t size,
                                                 BufferType type,
                                                 AccessPattern accessPattern,
                                                 std::string_view label) {
    return DawnBuffer::Make(this->dawnSharedContext(), size, type, accessPattern, label);
}

sk_sp<Sampler> DawnResourceProvider::createSampler(const SamplerDesc& samplerDesc) {
    return DawnSampler::Make(this->dawnSharedContext(), samplerDesc);
}

BackendTexture DawnResourceProvider::onCreateBackendTexture(SkISize dimensions,
                                                            const TextureInfo& info) {
    wgpu::Texture texture =
            DawnTexture::MakeDawnTexture(this->dawnSharedContext(), dimensions, info);
    return texture ? BackendTextures::MakeDawn(texture.MoveToCHandle()) : BackendTexture{};
}

void DawnResourceProvider::onDeleteBackendTexture(const BackendTexture& texture) {
    SkASSERT(texture.isValid() && texture.backend() == BackendApi::kDawn);
    wgpu::TextureView::Acquire(BackendTextures::GetDawnTextureViewPtr(texture));
    wgpu::Texture::Acquire(BackendTextures::GetDawnTexturePtr(texture)).Destroy();
}

DawnSharedContext* DawnResourceProvider::dawnSharedContext() const {
    return static_cast<DawnSharedContext*>(fSharedContext);
}

sk_sp<DawnBuffer> DawnResourceProvider::findOrCreateDawnBuffer(size_t size,
                                                               BufferType type,
                                                               AccessPattern accessPattern,
                                                               std::string_view label) {
    sk_sp<Buffer> buffer = this->findOrCreateNonShareableBuffer(size, type, accessPattern, label);
    return sk_sp<DawnBuffer>(static_cast<DawnBuffer*>(buffer.release()));
}

const wgpu::Buffer& DawnResourceProvider::getOrCreateNullBuffer() {
    if (!fNullBuffer) {
        void* raw = skia_rs_graphite_dawn_create_null_buffer(
                this->dawnSharedContext()->device().Get(),
                fSharedContext->caps()->setBackendLabels() ? 1 : 0);
        fNullBuffer = wgpu::Buffer::Acquire(static_cast<WGPUBuffer>(raw));
        SkASSERT(fNullBuffer);
    }
    return fNullBuffer;
}

const wgpu::TextureView& DawnResourceProvider::getOrCreateNullTextureView() {
    if (!fNullTextureView) {
        void* raw = skia_rs_graphite_dawn_create_null_texture_view(
                this->dawnSharedContext()->device().Get(),
                fSharedContext->caps()->setBackendLabels() ? 1 : 0);
        fNullTextureView = wgpu::TextureView::Acquire(static_cast<WGPUTextureView>(raw));
        SkASSERT(fNullTextureView);
    }
    return fNullTextureView;
}

wgpu::BindGroup DawnResourceProvider::createBindGroup(SkSpan<wgpu::BindGroupEntry> entries,
                                                      const wgpu::BindGroupLayout layout) {
    wgpu::BindGroupDescriptor desc;
    desc.layout = layout;
    desc.entryCount = entries.size();
    desc.entries = entries.data();
    return this->dawnSharedContext()->device().CreateBindGroup(&desc);
}

wgpu::BindGroup DawnResourceProvider::findOrCreateSingleUniformBindGroup(
        const BindBufferInfo& bufferInfo) {
    SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)
    SkASSERT(this->dawnSharedContext()
                     ->dawnCaps()
                     ->resourceBindingRequirements()
                     .fUsePushConstantsForIntrinsicConstants);

    auto buffer = static_cast<const DawnBuffer*>(bufferInfo.fBuffer);
    if (auto cached = buffer->getCachedSingleBufferBindGroup(bufferInfo.fSize)) {
        return *cached;
    }

    auto* sc = this->dawnSharedContext();
    bool storageSupport = sc->caps()->storageBufferSupport();
    void* raw = skia_rs_graphite_dawn_create_single_uniform_bind_group(
            sc->device().Get(),
            sc->getUniformBuffersBindGroupLayout(wgpu::ShaderStage::None).Get(),
            this->getOrCreateNullBuffer().Get(),
            buffer->dawnBuffer().Get(),
            bufferInfo.fSize,
            storageSupport ? 1 : 0,
            storageSupport ? nullptr : this->getOrCreateNullTextureView().Get());
    wgpu::BindGroup bindGroup = wgpu::BindGroup::Acquire(static_cast<WGPUBindGroup>(raw));
    buffer->addCachedSingleBufferBindGroup(bindGroup, bufferInfo.fSize);
    return bindGroup;
}

wgpu::BindGroup DawnResourceProvider::findOrCreateSingleTextureSamplerBindGroup(
        const DawnSampler* sampler, const DawnTexture* texture) {
    SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)
    if (auto cached = texture->getCachedSingleTextureBindGroup(sampler)) {
        return *cached;
    }
    auto* sc = this->dawnSharedContext();
    void* raw = skia_rs_graphite_dawn_create_single_tex_sampler_bind_group(
            sc->device().Get(),
            sc->getSingleTextureSamplerBindGroupLayout().Get(),
            sampler->dawnSampler().Get(),
            texture->sampleTextureView().Get());
    wgpu::BindGroup bindGroup = wgpu::BindGroup::Acquire(static_cast<WGPUBindGroup>(raw));
    texture->addCachedSingleTextureBindGroup(bindGroup, sampler);
    return bindGroup;
}

void DawnResourceProvider::onFreeGpuResources() {
    SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)
    fIntrinsicConstantsManager->freeGpuResources();
}

void DawnResourceProvider::onPurgeResourcesNotUsedSince(
        StdSteadyClock::time_point purgeTime,
        std::optional<StdSteadyClock::time_point> quitPurgingTime) {
    fIntrinsicConstantsManager->purgeResourcesNotUsedSince(purgeTime, quitPurgingTime);
}

BindBufferInfo DawnResourceProvider::findOrCreateIntrinsicBindBufferInfo(
        DawnCommandBuffer* cb, UniformDataBlock intrinsicValues) {
    return fIntrinsicConstantsManager->add(cb, intrinsicValues);
}

void DawnResourceProvider::releasePendingIntrinsicBuffers() {
    fIntrinsicConstantsManager->releasePendingIntrinsicBuffers();
}

DawnThreadSafeResourceProvider::DawnThreadSafeResourceProvider(
        std::unique_ptr<ResourceProvider> resourceProvider)
        : ThreadSafeResourceProvider(std::move(resourceProvider)) {}

}  // namespace skgpu::graphite
