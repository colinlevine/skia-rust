/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (`skia-rs-graphite-precompile`):
//   PrecompileContext, PublicPrecompile.

#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkTypes.h"
#include "include/gpu/graphite/PrecompileContext.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/graphite/GlobalCache.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/SerializationUtils.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/rust_bridge/gen/skia_rs_graphite_precompile.h"

#if defined(SK_ENABLE_PRECOMPILE)
#include "include/gpu/graphite/precompile/Precompile.h"
#include "include/gpu/graphite/precompile/PrecompileColorFilter.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/GraphicsPipeline.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/GraphicsPipelineHandle.h"
#include "src/gpu/graphite/KeyContext.h"
#include "src/gpu/graphite/PipelineCreationTask.h"
#include "src/gpu/graphite/PipelineManager.h"
#include "src/gpu/graphite/PrecompileContextPriv.h"
#include "src/gpu/graphite/PrecompileInternal.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/UniquePaintParamsID.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/precompile/PaintOptionsPriv.h"
#include "src/gpu/graphite/precompile/PrecompileColorFiltersPriv.h"
#endif

#include <chrono>
#include <cstddef>
#include <cstdint>
#include <string>

static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::StatOptions::kPrecompile) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::StatOptions::kPipelineCache) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::ExternalFormatResult::kInvalid) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::ExternalFormatResult::kNoExternalFormat) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::ExternalFormatResult::kHasExternalFormat) == 2);

namespace skgpu::graphite {

#undef ASSERT_SINGLE_OWNER
#define ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(&fSingleOwner)

PrecompileContext::~PrecompileContext() { ASSERT_SINGLE_OWNER }

PrecompileContext::PrecompileContext(sk_sp<SharedContext> sharedContext)
        : fSharedContext(std::move(sharedContext)) {}

void PrecompileContext::purgePipelinesNotUsedInMs(std::chrono::milliseconds msNotUsed) {
    ASSERT_SINGLE_OWNER
    int64_t nowNs = std::chrono::duration_cast<std::chrono::nanoseconds>(
                            skgpu::StdSteadyClock::now().time_since_epoch())
                            .count();
    int64_t cutoffNs = skia_rs_graphite_precompile_compute_purge_cutoff_ns(
            nowNs, static_cast<int64_t>(msNotUsed.count()));
    fSharedContext->globalCache()->purgePipelinesNotUsedSince(
            skgpu::StdSteadyClock::time_point(std::chrono::nanoseconds(cutoffNs)));
}

void PrecompileContext::reportPipelineStats(StatOptions option) {
    ASSERT_SINGLE_OWNER
    if (skia_rs_graphite_precompile_decide_stats_action(static_cast<int32_t>(option)) == 0) {
        fSharedContext->globalCache()->reportPrecompileStats();
    } else {
        fSharedContext->globalCache()->reportCacheStats();
    }
}

bool PrecompileContext::precompile(sk_sp<SkData> serializedPipelineKey) {
#if defined(SK_ENABLE_PRECOMPILE)
    GraphicsPipelineDesc pipelineDesc;
    RenderPassDesc renderPassDesc;
    if (!DataToPipelineDesc(fSharedContext->caps(), fSharedContext->shaderCodeDictionary(),
                            serializedPipelineKey.get(), &pipelineDesc, &renderPassDesc)) {
        return false;
    }
    (void)fSharedContext->pipelineManager()->createHandle(
            fSharedContext.get(), sk_make_sp<RuntimeEffectDictionary>(),
            pipelineDesc, renderPassDesc, PipelineCreationFlags::kForPrecompilation);
    return true;
#else
    return false;
#endif
}

std::string PrecompileContext::getPipelineLabel(sk_sp<SkData> serializedPipelineKey,
                                                uint32_t* uniqueHash) {
    if (uniqueHash) { *uniqueHash = 0; }
#if defined(SK_ENABLE_PRECOMPILE)
    GraphicsPipelineDesc pipelineDesc;
    RenderPassDesc renderPassDesc;
    if (!DataToPipelineDesc(fSharedContext->caps(), fSharedContext->shaderCodeDictionary(),
                            serializedPipelineKey.get(), &pipelineDesc, &renderPassDesc)) {
        return "";
    }
    const RenderStep* step = fSharedContext->rendererProvider()->lookup(pipelineDesc.renderStepID());
    if (!step) {
        return "";
    }
    if (uniqueHash) {
        *uniqueHash = fSharedContext->caps()
                              ->makeGraphicsPipelineKey(pipelineDesc, renderPassDesc)
                              .hash();
    }
    return GetPipelineLabel(fSharedContext->caps(), fSharedContext->shaderCodeDictionary(),
                            renderPassDesc, step, pipelineDesc.paintParamsID());
#else
    return "";
#endif
}

PrecompileContext::ExternalFormatResult PrecompileContext::containsExternalFormat(
        sk_sp<SkData> serializedPipelineKey) const {
#if defined(SK_ENABLE_PRECOMPILE)
    bool hasExt = false;
    if (!DataContainsExternalFormat(fSharedContext->caps(), fSharedContext->shaderCodeDictionary(),
                                    serializedPipelineKey.get(), &hasExt)) {
        return ExternalFormatResult::kInvalid;
    }
    return hasExt ? ExternalFormatResult::kHasExternalFormat
                  : ExternalFormatResult::kNoExternalFormat;
#else
    return ExternalFormatResult::kInvalid;
#endif
}

#if defined(SK_ENABLE_PRECOMPILE)

namespace {

void compile_rust(SharedContext* sharedContext, const KeyContext& keyContext,
                  UniquePaintParamsID uniqueID, DrawTypeFlags drawTypes,
                  const RenderPassDesc& renderPassDesc, bool withPrimitiveBlender,
                  Coverage coverage) {
    const RendererProvider* rendererProvider = sharedContext->rendererProvider();
    PipelineManager* pipelineManager = sharedContext->pipelineManager();
    const TextureFormat dsFormat = renderPassDesc.fDepthStencilAttachment.fFormat;
    const bool dsHasDepth = TextureFormatHasDepth(dsFormat);
    const bool dsHasStencil = TextureFormatHasStencil(dsFormat);
    const bool isSingleSampled = (renderPassDesc.fSampleCount == SampleCount::k1);

    for (const Renderer* r : rendererProvider->renderers()) {
        if (!skia_rs_graphite_precompile_renderer_matches_pass(
                    static_cast<uint16_t>(r->drawTypes()), r->emitsPrimitiveColor(),
                    static_cast<int32_t>(r->coverage()), r->requiresDepth(),
                    r->usesStencil(), r->requiresMSAA(),
                    static_cast<uint16_t>(drawTypes), withPrimitiveBlender,
                    static_cast<int32_t>(coverage), dsHasDepth, dsHasStencil, isSingleSampled)) {
            continue;
        }
        for (auto&& s : r->steps()) {
            SkASSERT(!s->performsShading() || s->emitsPrimitiveColor() == withPrimitiveBlender);
            UniquePaintParamsID paintID(skia_rs_graphite_precompile_step_paint_id(
                    s->performsShading(), uniqueID.asUInt(), UniquePaintParamsID::Invalid().asUInt()));
            (void)pipelineManager->createHandle(
                    sharedContext, keyContext.rtEffectDict(),
                    {s->renderStepID(), paintID}, renderPassDesc,
                    PipelineCreationFlags::kForPrecompilation);
        }
    }
}

} // anonymous namespace

void Precompile(PrecompileContext* precompileContext, const PaintOptions& options,
                DrawTypeFlags drawTypes, SkSpan<const RenderPassProperties> renderPassProperties) {
    ShaderCodeDictionary* dict = precompileContext->priv().shaderCodeDictionary();
    const RendererProvider* rendererProvider = precompileContext->priv().rendererProvider();
    SharedContext* sharedContext = precompileContext->priv().sharedContext();
    PipelineManager* pipelineManager = sharedContext->pipelineManager();
    const Caps* caps = precompileContext->priv().caps();
    sk_sp<RuntimeEffectDictionary> rtEffectDict = sk_make_sp<RuntimeEffectDictionary>();

    for (const RenderPassProperties& rpp : renderPassProperties) {
        TextureInfo info = caps->getDefaultSampledTextureInfo(
                rpp.fDstCT, Mipmapped::kNo, Protected::kNo, Renderable::kYes);
        std::optional<Swizzle> writeSwizzle =
                WriteSwizzleForColorType(rpp.fDstCT, TextureInfoPriv::ViewFormat(info));
        if (!writeSwizzle.has_value()) { continue; }

        uint8_t loadOpsRaw[2] = {};
        size_t numLoadOps = skia_rs_graphite_precompile_compute_load_ops(
                rpp.fRequiresMSAA, caps->msaaRenderToSingleSampledSupport(),
                caps->loadOpAffectsMSAAPipelines(), loadOpsRaw);
        PrecompilePassStepFfi steps[9] = {};
        size_t numSteps = skia_rs_graphite_precompile_build_pass_plan(
                static_cast<uint16_t>(drawTypes), static_cast<int32_t>(rpp.fDSFlags), steps);

        for (size_t loadOpIndex = 0; loadOpIndex < numLoadOps; ++loadOpIndex) {
            const RenderPassDesc renderPassDesc = RenderPassDesc::Make(
                    caps, info, static_cast<LoadOp>(loadOpsRaw[loadOpIndex]), StoreOp::kStore,
                    rpp.fDSFlags, {0.0f, 0.0f, 0.0f, 0.0f}, rpp.fRequiresMSAA,
                    *writeSwizzle, caps->getDstReadStrategy());
            PipelineDataGatherer gatherer(Layout::kMetal);
            PaintParamsKeyBuilder builder(dict);
            KeyContext keyContext(caps, &builder, &gatherer, dict, rtEffectDict,
                                  SkColorInfo(rpp.fDstCT, kPremul_SkAlphaType, rpp.fDstCS));

            for (size_t stepIdx = 0; stepIdx < numSteps; ++stepIdx) {
                const PrecompilePassStepFfi& step = steps[stepIdx];
                DrawTypeFlags stepDT = static_cast<DrawTypeFlags>(step.draw_types);
                Coverage stepCov = static_cast<Coverage>(step.coverage);
                switch (step.kind) {
                    case 0: case 3: case 4:
                        PrecompileCombinations(sharedContext, options, keyContext, stepDT,
                                               step.with_primitive_blender, stepCov, renderPassDesc);
                        break;
                    case 1: {
                        const RenderStep* rs = rendererProvider->lookup(
                                RenderStep::RenderStepID::kCoverBounds_InverseCover);
                        (void)pipelineManager->createHandle(
                                sharedContext, keyContext.rtEffectDict(),
                                {rs->renderStepID(), UniquePaintParamsID::Invalid()},
                                renderPassDesc, PipelineCreationFlags::kForPrecompilation);
                        break;
                    }
                    case 2: {
                        PaintOptions tmp = options;
                        tmp.setShaders({});
                        tmp.priv().setPrimitiveBlendMode(SkBlendMode::kDstIn);
                        PrecompileCombinations(sharedContext, tmp, keyContext, stepDT,
                                               step.with_primitive_blender, stepCov, renderPassDesc);
                        break;
                    }
                    case 5: {
                        PaintOptions newOptions;
                        newOptions.setBlendModes(SKSPAN_INIT_ONE(SkBlendMode::kSrcOver));
                        PrecompileCombinations(sharedContext, newOptions, keyContext, stepDT,
                                               step.with_primitive_blender, stepCov, renderPassDesc);
                        break;
                    }
                    case 6: {
                        PaintOptions newOptions;
                        newOptions.setBlendModes(SKSPAN_INIT_ONE(SkBlendMode::kSrcOver));
                        newOptions.setColorFilters({{PrecompileColorFilters::Compose(
                                {{PrecompileColorFilters::Blend(SKSPAN_INIT_ONE(SkBlendMode::kModulate))}},
                                {{PrecompileColorFiltersPriv::Gaussian()}})}});
                        newOptions.priv().setPrimitiveBlendMode(SkBlendMode::kDst);
                        newOptions.priv().setSkipColorXform(true);
                        PrecompileCombinations(sharedContext, newOptions, keyContext, stepDT,
                                               step.with_primitive_blender, stepCov, renderPassDesc);
                        break;
                    }
                    default: SkUNREACHABLE;
                }
            }
        }
    }
}

void PrecompileCombinations(SharedContext* sharedContext, const PaintOptions& options,
                            const KeyContext& keyContext, DrawTypeFlags drawTypes,
                            bool withPrimitiveBlender, Coverage coverage,
                            const RenderPassDesc& renderPassDescIn) {
    if (drawTypes == DrawTypeFlags::kNone) { return; }
    options.priv().buildCombinations(
            keyContext, drawTypes, withPrimitiveBlender, coverage, renderPassDescIn,
            [sharedContext, &keyContext](UniquePaintParamsID uniqueID, DrawTypeFlags dt,
                                         bool withPB, Coverage cov, const RenderPassDesc& rpd) {
                compile_rust(sharedContext, keyContext, uniqueID, dt, rpd, withPB, cov);
            });
}

#endif // SK_ENABLE_PRECOMPILE

} // namespace skgpu::graphite
