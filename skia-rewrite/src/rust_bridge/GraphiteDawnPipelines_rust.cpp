/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (Graphite Dawn Pipelines):
// Replaces `DawnGraphicsPipeline.cpp` and `DawnComputePipeline.cpp`.

#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/dawn/DawnGraphiteTypes.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/SkSLToBackend.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ComputePipelineDesc.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/ShaderInfo.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/ThreadSafeResourceProvider.h"
#include "src/gpu/graphite/dawn/DawnCaps.h"
#include "src/gpu/graphite/dawn/DawnComputePipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphicsPipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphiteUtils.h"
#include "src/gpu/graphite/dawn/DawnResourceProvider.h"
#include "src/gpu/graphite/dawn/DawnSampler.h"
#include "src/gpu/graphite/dawn/DawnSharedContext.h"
#include "src/gpu/graphite/layout/Attribute.h"
#include "src/rust_bridge/gen/skia_rs_graphite_dawn.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/ir/SkSLProgram.h"

#include "webgpu/webgpu_cpp.h"  // NO_G3_REWRITE

#include <atomic>
#include <cstdint>
#include <limits>
#include <optional>
#include <string>
#include <vector>

using namespace skia_private;

namespace {

#ifndef SKIA_RS_U_void_anonymous_dawn_log_err_cb_void_const_uint8__a26bc0
#define SKIA_RS_U_void_anonymous_dawn_log_err_cb_void_const_uint8__a26bc0
void dawn_log_err_cb(void*, const uint8_t* msg, size_t len) {
    SKIA_LOG_E("%.*s", static_cast<int>(len), reinterpret_cast<const char*>(msg));
}
#endif

struct AsyncPipelineCreationBase {
    AsyncPipelineCreationBase(const skgpu::UniqueKey& key) : fKey(key) {}
    wgpu::RenderPipeline fRenderPipeline;
    std::string fErrorMessage;
    std::atomic<bool> fFinished = false;
    skgpu::UniqueKey fKey;
#if SK_HISTOGRAMS_ENABLED
    skgpu::StdSteadyClock::time_point fStartTime;
    bool fFromPrecompile;
    bool fAsynchronous = false;
#endif
};

void log_pipeline_creation(const AsyncPipelineCreationBase* apcb) {
#if SK_HISTOGRAMS_ENABLED
    [[maybe_unused]] static constexpr int kBucketCount = 100;
    [[maybe_unused]] static constexpr int kOneSecInUS = 1000000;
    SkASSERT(apcb->fFinished);
    if (!apcb->fRenderPipeline) {
        return;
    }
    [[maybe_unused]] auto micros_since = [](skgpu::StdSteadyClock::time_point start) {
        return std::chrono::duration_cast<std::chrono::microseconds>(
                       skgpu::StdSteadyClock::now() - start)
                .count();
    };
    if (apcb->fFromPrecompile) {
        SkASSERT(!apcb->fAsynchronous);
        SK_HISTOGRAM_CUSTOM_MICROSECONDS_TIMES("Graphite.PipelineCreationTimes.Precompile",
                                               micros_since(apcb->fStartTime),
                                               1,
                                               kOneSecInUS,
                                               kBucketCount);
    } else if (apcb->fAsynchronous) {
        SK_HISTOGRAM_CUSTOM_MICROSECONDS_TIMES("Graphite.PipelineCreationTimes.Asynchronous",
                                               micros_since(apcb->fStartTime),
                                               1,
                                               kOneSecInUS,
                                               kBucketCount);
    } else {
        SK_HISTOGRAM_CUSTOM_MICROSECONDS_TIMES("Graphite.PipelineCreationTimes.Synchronous",
                                               micros_since(apcb->fStartTime),
                                               1,
                                               kOneSecInUS,
                                               kBucketCount);
    }
#else
    (void)apcb;
#endif
}

void async_pipeline_cb(uint32_t status,
                       void* pipeline,
                       const uint8_t* msgPtr,
                       size_t msgLen,
                       void* userdata) {
    auto* apcb = static_cast<AsyncPipelineCreationBase*>(userdata);
    if (status != static_cast<uint32_t>(wgpu::CreatePipelineAsyncStatus::Success)) {
        apcb->fErrorMessage =
                (msgPtr && msgLen > 0) ? std::string(reinterpret_cast<const char*>(msgPtr), msgLen)
                                       : std::string();
        SKIA_LOG_E("Failed to create render pipeline (%d): %s",
                   static_cast<int>(status),
                   apcb->fErrorMessage.c_str());
        apcb->fRenderPipeline = nullptr;
    } else {
        apcb->fRenderPipeline =
                wgpu::RenderPipeline::Acquire(static_cast<WGPURenderPipeline>(pipeline));
    }
    apcb->fFinished = true;
    log_pipeline_creation(apcb);
}

struct ComputeShaderInfo {
    wgpu::ShaderModule fModule;
    std::string fEntryPoint;
};

ComputeShaderInfo compile_compute_shader_module(
        const skgpu::graphite::DawnSharedContext* sharedContext,
        const skgpu::graphite::ComputePipelineDesc& pipelineDesc) {
    SkASSERT(sharedContext);
    ComputeShaderInfo info;
    const auto* caps = static_cast<const skgpu::graphite::DawnCaps*>(sharedContext->caps());
    const skgpu::graphite::ComputeStep* step = pipelineDesc.computeStep();
    skgpu::ShaderErrorHandler* errorHandler = caps->shaderErrorHandler();

    if (step->supportsNativeShader()) {
        auto nativeShader =
                step->nativeShaderSource(skgpu::graphite::ComputeStep::NativeShaderFormat::kWGSL);
        SkSL::NativeShader wgsl;
        wgsl.fText = nativeShader.fSource;
        if (!skgpu::graphite::DawnCompileWGSLShaderModule(
                    sharedContext, step->name(), wgsl, &info.fModule, errorHandler)) {
            return {};
        }
        info.fEntryPoint = std::move(nativeShader.fEntryPoint);
    } else {
        SkSL::NativeShader wgsl;
        SkSL::Program::Interface interface;
        SkSL::ProgramSettings settings;
        settings.fForceHighPrecision = !caps->supportsHalfPrecision();
        std::string sksl = skgpu::graphite::BuildComputeSkSL(caps, step, skgpu::BackendApi::kDawn);
        if (skgpu::SkSLToWGSL(caps->shaderCaps(),
                              sksl,
                              SkSL::ProgramKind::kCompute,
                              settings,
                              &wgsl,
                              &interface,
                              errorHandler)) {
            if (!skgpu::graphite::DawnCompileWGSLShaderModule(
                        sharedContext, step->name(), wgsl, &info.fModule, errorHandler)) {
                return {};
            }
            info.fEntryPoint = "main";
        }
    }
    return info;
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// 1. DawnGraphicsPipeline
// ============================================================================

struct DawnGraphicsPipeline::AsyncPipelineCreation : public AsyncPipelineCreationBase {
    AsyncPipelineCreation(const UniqueKey& key) : AsyncPipelineCreationBase(key) {}
    uint64_t fFutureId = 0;
};

sk_sp<DawnGraphicsPipeline> DawnGraphicsPipeline::Make(
        const DawnSharedContext* sharedContext,
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    const DawnCaps& caps = *static_cast<const DawnCaps*>(sharedContext->caps());
    SkSL::Program::Interface vsInterface, fsInterface;
    SkSL::ProgramSettings settings;
    settings.fSharpenTextures = true;
    settings.fForceNoRTFlip = true;
    settings.fForceHighPrecision = !caps.supportsHalfPrecision();

    ShaderErrorHandler* errorHandler = caps.shaderErrorHandler();
    const RenderStep* step = sharedContext->rendererProvider()->lookup(pipelineDesc.renderStepID());

    SkSL::NativeShader vsCode, fsCode;
    wgpu::ShaderModule fsModule, vsModule;
    TArray<SamplerDesc> samplerDescArr{};
    std::unique_ptr<ShaderInfo> shaderInfo = ShaderInfo::Make(&caps,
                                                              sharedContext->shaderCodeDictionary(),
                                                              runtimeDict,
                                                              renderPassDesc,
                                                              step,
                                                              pipelineDesc.paintParamsID(),
                                                              &samplerDescArr);

    const std::string& fsSkSL = shaderInfo->fragmentSkSL();
    const BlendInfo& blendInfo = shaderInfo->blendInfo();
    const int numTexturesAndSamplers = shaderInfo->numFragmentTexturesAndSamplers();
    const bool hasFragmentSkSL = !fsSkSL.empty();

    if (hasFragmentSkSL) {
        if (!skgpu::SkSLToWGSL(caps.shaderCaps(),
                               fsSkSL,
                               SkSL::ProgramKind::kGraphiteFragment,
                               settings,
                               &fsCode,
                               &fsInterface,
                               errorHandler) ||
            !DawnCompileWGSLShaderModule(
                    sharedContext, shaderInfo->fsLabel().c_str(), fsCode, &fsModule, errorHandler)) {
            return {};
        }
    }
    if (!skgpu::SkSLToWGSL(caps.shaderCaps(),
                           shaderInfo->vertexSkSL(),
                           SkSL::ProgramKind::kGraphiteVertex,
                           settings,
                           &vsCode,
                           &vsInterface,
                           errorHandler) ||
        !DawnCompileWGSLShaderModule(
                sharedContext, shaderInfo->vsLabel().c_str(), vsCode, &vsModule, errorHandler)) {
        return {};
    }

    auto extractAttrs = [](SkSpan<const Attribute> attrs,
                           std::vector<uint8_t>& types,
                           std::vector<uint32_t>& sizes) {
        types.resize(attrs.size());
        sizes.resize(attrs.size());
        for (size_t i = 0; i < attrs.size(); ++i) {
            types[i] = static_cast<uint8_t>(attrs[i].cpuType());
            sizes[i] = static_cast<uint32_t>(attrs[i].sizeAlign4());
        }
    };
    std::vector<uint8_t> staticTypes, appendTypes;
    std::vector<uint32_t> staticSizes, appendSizes;
    extractAttrs(step->staticAttributes(), staticTypes, staticSizes);
    extractAttrs(shaderInfo->appendAttributes(), appendTypes, appendSizes);

    TArray<sk_sp<DawnSampler>> immutableSamplers;
    std::vector<void*> staticSamplerHandles;
    if (numTexturesAndSamplers > 0 && !samplerDescArr.empty()) {
        immutableSamplers.reset(samplerDescArr.size());
        staticSamplerHandles.resize(samplerDescArr.size(), nullptr);
        for (int i = 0; i < samplerDescArr.size(); ++i) {
            if (samplerDescArr[i].isImmutable()) {
                sk_sp<Sampler> s =
                        sharedContext->threadSafeResourceProvider()->findOrCreateCompatibleSampler(
                                samplerDescArr[i]);
                if (!s) {
                    SKIA_LOG_E("Failed to find/create immutable sampler for pipeline");
                    return {};
                }
                auto dawnS = sk_ref_sp<DawnSampler>(static_cast<DawnSampler*>(s.get()));
                staticSamplerHandles[i] = dawnS->dawnSampler().Get();
                immutableSamplers[i] = std::move(dawnS);
            }
        }
    }

    const auto& [depthSettings, stencilSettings] = shaderInfo->depthStencilSettings();
    DawnGraphicsPipelineInput rsIn{};
    rsIn.has_fragment_sksl = hasFragmentSkSL ? 1 : 0;
    rsIn.dual_source_blending = caps.shaderCaps()->fDualSourceBlendingSupport ? 1 : 0;
    rsIn.blend_equation = static_cast<uint8_t>(blendInfo.fEquation);
    rsIn.blend_src_coeff = static_cast<uint8_t>(blendInfo.fSrcBlend);
    rsIn.blend_dst_coeff = static_cast<uint8_t>(blendInfo.fDstBlend);
    rsIn.blend_writes_color = blendInfo.fWritesColor ? 1 : 0;
    rsIn.color_format = static_cast<uint8_t>(renderPassDesc.fColorAttachment.fFormat);
    rsIn.resolve_format = static_cast<uint8_t>(renderPassDesc.fColorResolveAttachment.fFormat);
    rsIn.resolve_load_op = static_cast<uint8_t>(renderPassDesc.fColorResolveAttachment.fLoadOp);
    rsIn.load_op_affects_msaa_pipelines =
            sharedContext->dawnCaps()->loadOpAffectsMSAAPipelines() ? 1 : 0;
    rsIn.ds_format = static_cast<uint8_t>(renderPassDesc.fDepthStencilAttachment.fFormat);
    rsIn.depth_enabled = depthSettings.enabled() ? 1 : 0;
    rsIn.depth_write_enabled = depthSettings.fWriteEnabled ? 1 : 0;
    rsIn.depth_compare_op = static_cast<uint8_t>(depthSettings.fCompareOp);
    rsIn.stencil_enabled = stencilSettings.enabled() ? 1 : 0;
    rsIn.stencil_front_compare = static_cast<uint8_t>(stencilSettings.fFrontFace.fCompareOp);
    rsIn.stencil_front_fail = static_cast<uint8_t>(stencilSettings.fFrontFace.fStencilFailOp);
    rsIn.stencil_front_depth_fail = static_cast<uint8_t>(stencilSettings.fFrontFace.fDepthFailOp);
    rsIn.stencil_front_pass =
            static_cast<uint8_t>(stencilSettings.fFrontFace.fDepthStencilPassOp);
    rsIn.stencil_back_compare = static_cast<uint8_t>(stencilSettings.fBackFace.fCompareOp);
    rsIn.stencil_back_fail = static_cast<uint8_t>(stencilSettings.fBackFace.fStencilFailOp);
    rsIn.stencil_back_depth_fail = static_cast<uint8_t>(stencilSettings.fBackFace.fDepthFailOp);
    rsIn.stencil_back_pass = static_cast<uint8_t>(stencilSettings.fBackFace.fDepthStencilPassOp);
    rsIn.stencil_read_mask = stencilSettings.fReadMask;
    rsIn.stencil_write_mask = stencilSettings.fWriteMask;
    rsIn.vs_uses_storage = shaderInfo->vsUsesStorage() ? 1 : 0;
    rsIn.fs_uses_storage = shaderInfo->fsUsesStorage() ? 1 : 0;
    rsIn.num_textures_and_samplers = numTexturesAndSamplers;
    rsIn.first_sampler_is_immutable =
            (!samplerDescArr.empty() && samplerDescArr[0].isImmutable()) ? 1 : 0;
    rsIn.use_push_constants =
            caps.resourceBindingRequirements().fUsePushConstantsForIntrinsicConstants ? 1 : 0;
    rsIn.appends_vertices = step->appendsVertices() ? 1 : 0;
    rsIn.primitive_type = static_cast<uint8_t>(step->primitiveType());
    rsIn.sample_count = static_cast<uint8_t>(renderPassDesc.fSampleCount);
    rsIn.caps_use_async_pipeline_creation = caps.useAsyncPipelineCreation() ? 1 : 0;
    rsIn.pipeline_creation_flags = static_cast<uint8_t>(pipelineCreationFlags.value());

    void* uniformBgls[4] = {
            sharedContext->getUniformBuffersBindGroupLayout(wgpu::ShaderStage::None).Get(),
            sharedContext->getUniformBuffersBindGroupLayout(wgpu::ShaderStage::Vertex).Get(),
            sharedContext->getUniformBuffersBindGroupLayout(wgpu::ShaderStage::Fragment).Get(),
            sharedContext
                    ->getUniformBuffersBindGroupLayout(wgpu::ShaderStage::Vertex |
                                                       wgpu::ShaderStage::Fragment)
                    .Get(),
    };

    auto asyncCreation = std::make_unique<AsyncPipelineCreation>(pipelineKey);
#if SK_HISTOGRAMS_ENABLED
    asyncCreation->fStartTime = skgpu::StdSteadyClock::now();
#endif

    SkiaRsDawnGraphicsPipelineOut out{};
    const auto& pipeLbl = shaderInfo->pipelineLabel();
    const auto& vsLbl = shaderInfo->vsLabel();
    const auto& fsLbl = shaderInfo->fsLabel();
    skia_rs_graphite_dawn_create_graphics_pipeline(
            sharedContext->instance().Get(),
            sharedContext->device().Get(),
            &rsIn,
            reinterpret_cast<const uint8_t*>(pipeLbl.data()),
            pipeLbl.size(),
            reinterpret_cast<const uint8_t*>(vsLbl.data()),
            vsLbl.size(),
            reinterpret_cast<const uint8_t*>(fsLbl.data()),
            fsLbl.size(),
            caps.setBackendLabels() ? 1 : 0,
            caps.allowScopedErrorChecks() ? 1 : 0,
            vsModule.Get(),
            hasFragmentSkSL ? fsModule.Get() : sharedContext->noopFragment().Get(),
            uniformBgls,
            sharedContext->getSingleTextureSamplerBindGroupLayout().Get(),
            staticTypes.data(),
            staticSizes.data(),
            staticTypes.size(),
            appendTypes.data(),
            appendSizes.data(),
            appendTypes.size(),
            staticSamplerHandles.data(),
            staticSamplerHandles.size(),
            &async_pipeline_cb,
            asyncCreation.get(),
            &dawn_log_err_cb,
            nullptr,
            &out);
    if (!out.ok) {
        return nullptr;
    }

#if SK_HISTOGRAMS_ENABLED
    asyncCreation->fFromPrecompile = out.for_precompilation != 0;
    asyncCreation->fAsynchronous = out.used_async != 0;
#endif
    if (out.used_async) {
        asyncCreation->fFutureId = out.future_id;
    } else {
        asyncCreation->fRenderPipeline =
                wgpu::RenderPipeline::Acquire(static_cast<WGPURenderPipeline>(out.pipeline));
        asyncCreation->fFinished = true;
        log_pipeline_creation(asyncCreation.get());
    }

    BindGroupLayouts groupLayouts;
    groupLayouts[0] = sharedContext->getUniformBuffersBindGroupLayout(
            static_cast<wgpu::ShaderStage>(out.uniform_bgl_index));
    if (out.used_single_tex_bgl) {
        groupLayouts[1] = sharedContext->getSingleTextureSamplerBindGroupLayout();
    } else if (out.custom_tex_bgl) {
        groupLayouts[1] =
                wgpu::BindGroupLayout::Acquire(static_cast<WGPUBindGroupLayout>(out.custom_tex_bgl));
    }

    PipelineInfo pipelineInfo{*shaderInfo, pipelineCreationFlags, pipelineKey.hash(), compilationID};
#if defined(GPU_TEST_UTILS)
    pipelineInfo.fNativeVertexShader = std::move(vsCode.fText);
    pipelineInfo.fNativeFragmentShader = std::move(fsCode.fText);
#endif
    return sk_sp<DawnGraphicsPipeline>(new DawnGraphicsPipeline(sharedContext,
                                                                pipelineInfo,
                                                                pipeLbl,
                                                                std::move(asyncCreation),
                                                                std::move(groupLayouts),
                                                                step->primitiveType(),
                                                                stencilSettings.fReferenceValue,
                                                                std::move(immutableSamplers)));
}

DawnGraphicsPipeline::DawnGraphicsPipeline(
        const skgpu::graphite::SharedContext* sharedContext,
        const PipelineInfo& pipelineInfo,
        std::string_view pipelineLabel,
        std::unique_ptr<AsyncPipelineCreation> asyncCreationInfo,
        BindGroupLayouts groupLayouts,
        PrimitiveType primitiveType,
        uint32_t refValue,
        skia_private::TArray<sk_sp<DawnSampler>> immutableSamplers)
        : GraphicsPipeline(sharedContext, pipelineInfo, pipelineLabel)
        , fAsyncPipelineCreation(std::move(asyncCreationInfo))
        , fGroupLayouts(std::move(groupLayouts))
        , fPrimitiveType(primitiveType)
        , fStencilReferenceValue(refValue)
        , fImmutableSamplers(std::move(immutableSamplers)) {
    this->synchronizeBackendLabel();
}

DawnGraphicsPipeline::~DawnGraphicsPipeline() { this->freeGpuData(); }

void DawnGraphicsPipeline::freeGpuData() {
    (void)this->dawnRenderPipeline();
    fAsyncPipelineCreation = nullptr;
}

std::optional<std::string> DawnGraphicsPipeline::didAsyncCompilationFail() const {
    const uint8_t hasInfo = fAsyncPipelineCreation != nullptr ? 1 : 0;
    const uint8_t finished = (hasInfo && fAsyncPipelineCreation->fFinished) ? 1 : 0;
    const uint8_t hasPipe = (hasInfo && fAsyncPipelineCreation->fRenderPipeline) ? 1 : 0;
    const uint8_t* errPtr =
            hasInfo ? reinterpret_cast<const uint8_t*>(fAsyncPipelineCreation->fErrorMessage.data())
                    : nullptr;
    const size_t errLen = hasInfo ? fAsyncPipelineCreation->fErrorMessage.size() : 0;

    size_t outLen = 0;
    if (!skia_rs_graphite_dawn_check_async_pipeline_failed(
                hasInfo, finished, hasPipe, errPtr, errLen, nullptr, 0, &outLen)) {
        return std::nullopt;
    }
    std::string out(outLen, '\0');
    skia_rs_graphite_dawn_check_async_pipeline_failed(hasInfo,
                                                      finished,
                                                      hasPipe,
                                                      errPtr,
                                                      errLen,
                                                      reinterpret_cast<uint8_t*>(out.data()),
                                                      out.size(),
                                                      &outLen);
    return out;
}

const wgpu::RenderPipeline& DawnGraphicsPipeline::dawnRenderPipeline() const {
    if (!fAsyncPipelineCreation) {
        static const wgpu::RenderPipeline kNullPipeline = nullptr;
        return kNullPipeline;
    }
    if (fAsyncPipelineCreation->fFinished) {
        return fAsyncPipelineCreation->fRenderPipeline;
    }
    const auto& instance = static_cast<const DawnSharedContext*>(sharedContext())->instance();
    [[maybe_unused]] uint8_t ok = skia_rs_graphite_dawn_wait_future(
            instance.Get(),
            fAsyncPipelineCreation->fFutureId,
            std::numeric_limits<uint64_t>::max());
    SkASSERT(ok != 0);
    return fAsyncPipelineCreation->fRenderPipeline;
}

// ============================================================================
// 2. DawnComputePipeline
// ============================================================================

sk_sp<DawnComputePipeline> DawnComputePipeline::Make(const DawnSharedContext* sharedContext,
                                                     const ComputePipelineDesc& pipelineDesc) {
    auto [shaderModule, entryPointName] = compile_compute_shader_module(sharedContext, pipelineDesc);
    if (!shaderModule) {
        return nullptr;
    }

    const ComputeStep* step = pipelineDesc.computeStep();
    auto resources = step->resources();
    std::vector<uint8_t> resourceTypes;
    std::vector<uint32_t> storageFormats;
    resourceTypes.reserve(resources.size());
    storageFormats.reserve(resources.size());

    int declIdx = 0;
    for (const ComputeStep::ResourceDesc& r : resources) {
        resourceTypes.push_back(static_cast<uint8_t>(r.fType));
        if (r.fType == ComputeStep::ResourceType::kWriteOnlyStorageTexture) {
            auto [_, colorType] = step->calculateTextureParameters(declIdx, r);
            auto texInfo = sharedContext->caps()->getDefaultStorageTextureInfo(colorType);
            storageFormats.push_back(static_cast<uint32_t>(
                    TextureInfoPriv::Get<DawnTextureInfo>(texInfo).getViewFormat()));
        } else {
            storageFormats.push_back(0);
        }
        declIdx++;
    }

    void* rawPipe = nullptr;
    void* rawBgl = nullptr;
    const char* name = step->name();
    size_t nameLen = name ? std::char_traits<char>::length(name) : 0;
    if (!skia_rs_graphite_dawn_create_compute_pipeline(
                sharedContext->instance().Get(),
                sharedContext->device().Get(),
                shaderModule.Get(),
                reinterpret_cast<const uint8_t*>(entryPointName.data()),
                entryPointName.size(),
                reinterpret_cast<const uint8_t*>(name),
                nameLen,
                sharedContext->caps()->setBackendLabels() ? 1 : 0,
                sharedContext->dawnCaps()->allowScopedErrorChecks() ? 1 : 0,
                resourceTypes.data(),
                storageFormats.data(),
                resourceTypes.size(),
                &dawn_log_err_cb,
                nullptr,
                &rawPipe,
                &rawBgl)) {
        return nullptr;
    }

    return sk_sp<DawnComputePipeline>(new DawnComputePipeline(
            sharedContext,
            wgpu::ComputePipeline::Acquire(static_cast<WGPUComputePipeline>(rawPipe)),
            wgpu::BindGroupLayout::Acquire(static_cast<WGPUBindGroupLayout>(rawBgl))));
}

DawnComputePipeline::DawnComputePipeline(const SharedContext* sharedContext,
                                         wgpu::ComputePipeline pso,
                                         wgpu::BindGroupLayout groupLayout)
        : ComputePipeline(sharedContext)
        , fPipeline(std::move(pso))
        , fGroupLayout(std::move(groupLayout)) {}

void DawnComputePipeline::freeGpuData() {
    fPipeline = nullptr;
    fGroupLayout = nullptr;
}

}  // namespace skgpu::graphite
