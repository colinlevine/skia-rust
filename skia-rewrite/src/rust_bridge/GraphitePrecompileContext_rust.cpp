/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.21 C++/Rust FFI bridge replacing 2 C++ files:
//   src/gpu/graphite/PrecompileContext.cpp
//   src/gpu/graphite/PublicPrecompile.cpp

#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkTypes.h"
#include "include/gpu/graphite/PrecompileContext.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/graphite/GlobalCache.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/SerializationUtils.h"
#include "src/gpu/graphite/SharedContext.h"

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

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::StatOptions::kPrecompile) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::StatOptions::kPipelineCache) == 1);

static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::ExternalFormatResult::kInvalid) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::ExternalFormatResult::kNoExternalFormat) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileContext::ExternalFormatResult::kHasExternalFormat) == 2);

#if defined(SK_ENABLE_PRECOMPILE)
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kNone) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kSingleChannel) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kLCD) == 2);

static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kLoad) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kClear) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kDiscard) == 2);

static_assert(static_cast<int32_t>(skgpu::graphite::DepthStencilFlags::kNone) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::DepthStencilFlags::kDepth) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::DepthStencilFlags::kStencil) == 2);
static_assert(static_cast<int32_t>(skgpu::graphite::DepthStencilFlags::kDepthStencil) == 3);
#endif

namespace {

struct PrecompilePassStepFfi {
    int32_t kind;
    uint16_t draw_types;
    bool with_primitive_blender;
    int32_t coverage;
};

extern "C" {
int64_t skia_rs_graphite_precompile_compute_purge_cutoff_ns(int64_t now_ns, int64_t ms_not_used);
int32_t skia_rs_graphite_precompile_decide_stats_action(int32_t stat_option);

bool skia_rs_graphite_precompile_execute_precompile(
        bool precompile_enabled,
        void* ctx,
        bool (*deserialize_cb)(void*),
        void (*create_handle_cb)(void*));

bool skia_rs_graphite_precompile_execute_get_label(
        bool precompile_enabled,
        bool want_hash,
        void* ctx,
        bool (*deserialize_cb)(void*),
        bool (*has_step_cb)(void*),
        uint32_t (*compute_hash_cb)(void*),
        void (*format_label_cb)(void*),
        uint32_t* out_hash);

int32_t skia_rs_graphite_precompile_execute_contains_ext_format(
        bool precompile_enabled,
        void* ctx,
        bool (*check_ext_cb)(void*, bool*));

bool skia_rs_graphite_precompile_renderer_matches_pass(
        uint16_t r_draw_types,
        bool r_emits_prim_color,
        int32_t r_coverage,
        bool r_requires_depth,
        bool r_uses_stencil,
        bool r_requires_msaa,
        uint16_t p_draw_types,
        bool p_with_prim_blender,
        int32_t p_coverage,
        bool p_ds_has_depth,
        bool p_ds_has_stencil,
        bool p_is_single_sampled);

uint32_t skia_rs_graphite_precompile_step_paint_id(bool performs_shading,
                                                   uint32_t unique_id,
                                                   uint32_t invalid_id);

size_t skia_rs_graphite_precompile_compute_load_ops(bool requires_msaa,
                                                    bool msaa_rtss,
                                                    bool load_op_affects_msaa,
                                                    uint8_t* out_ops);

size_t skia_rs_graphite_precompile_build_pass_plan(uint16_t draw_types,
                                                   int32_t ds_flags,
                                                   PrecompilePassStepFfi* out_steps);
}

} // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// PrecompileContext
// ============================================================================

#define ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(&fSingleOwner)

PrecompileContext::~PrecompileContext() {
    ASSERT_SINGLE_OWNER
}

PrecompileContext::PrecompileContext(sk_sp<SharedContext> sharedContext)
        : fSharedContext(std::move(sharedContext)) {
}

void PrecompileContext::purgePipelinesNotUsedInMs(std::chrono::milliseconds msNotUsed) {
    ASSERT_SINGLE_OWNER

    auto now = skgpu::StdSteadyClock::now();
    int64_t nowNs = std::chrono::duration_cast<std::chrono::nanoseconds>(
                            now.time_since_epoch())
                            .count();
    int64_t cutoffNs = skia_rs_graphite_precompile_compute_purge_cutoff_ns(
            nowNs, static_cast<int64_t>(msNotUsed.count()));
    auto purgeTime = skgpu::StdSteadyClock::time_point(std::chrono::nanoseconds(cutoffNs));

    fSharedContext->globalCache()->purgePipelinesNotUsedSince(purgeTime);
}

void PrecompileContext::reportPipelineStats(StatOptions option) {
    ASSERT_SINGLE_OWNER

    int32_t action = skia_rs_graphite_precompile_decide_stats_action(static_cast<int32_t>(option));
    if (action == 0) {
        fSharedContext->globalCache()->reportPrecompileStats();
    } else {
        fSharedContext->globalCache()->reportCacheStats();
    }
}

bool PrecompileContext::precompile(sk_sp<SkData> serializedPipelineKey) {
#if defined(SK_ENABLE_PRECOMPILE)
    struct Ctx {
        SharedContext* sharedContext;
        SkData* keyData;
        sk_sp<RuntimeEffectDictionary> rtEffectDict;
        GraphicsPipelineDesc pipelineDesc;
        RenderPassDesc renderPassDesc;
    };
    Ctx ctx{
            fSharedContext.get(),
            serializedPipelineKey.get(),
            sk_make_sp<RuntimeEffectDictionary>(),
            {},
            {},
    };

    auto deserializeCb = [](void* raw) -> bool {
        auto* c = static_cast<Ctx*>(raw);
        return DataToPipelineDesc(c->sharedContext->caps(),
                                  c->sharedContext->shaderCodeDictionary(),
                                  c->keyData,
                                  &c->pipelineDesc,
                                  &c->renderPassDesc);
    };
    auto createHandleCb = [](void* raw) {
        auto* c = static_cast<Ctx*>(raw);
        GraphicsPipelineHandle handle = c->sharedContext->pipelineManager()->createHandle(
                c->sharedContext,
                c->rtEffectDict,
                c->pipelineDesc,
                c->renderPassDesc,
                PipelineCreationFlags::kForPrecompilation);
        (void)handle;
    };

    return skia_rs_graphite_precompile_execute_precompile(
            true, &ctx, deserializeCb, createHandleCb);
#else
    return skia_rs_graphite_precompile_execute_precompile(false, nullptr, nullptr, nullptr);
#endif
}

std::string PrecompileContext::getPipelineLabel(sk_sp<SkData> serializedPipelineKey,
                                                uint32_t* uniqueHash) {
    if (uniqueHash) {
        *uniqueHash = 0;
    }
#if defined(SK_ENABLE_PRECOMPILE)
    struct Ctx {
        SharedContext* sharedContext;
        SkData* keyData;
        GraphicsPipelineDesc pipelineDesc;
        RenderPassDesc renderPassDesc;
        const RenderStep* renderStep;
        std::string label;
    };
    Ctx ctx{
            fSharedContext.get(),
            serializedPipelineKey.get(),
            {},
            {},
            nullptr,
            {},
    };

    auto deserializeCb = [](void* raw) -> bool {
        auto* c = static_cast<Ctx*>(raw);
        return DataToPipelineDesc(c->sharedContext->caps(),
                                  c->sharedContext->shaderCodeDictionary(),
                                  c->keyData,
                                  &c->pipelineDesc,
                                  &c->renderPassDesc);
    };
    auto hasStepCb = [](void* raw) -> bool {
        auto* c = static_cast<Ctx*>(raw);
        c->renderStep = c->sharedContext->rendererProvider()->lookup(c->pipelineDesc.renderStepID());
        return c->renderStep != nullptr;
    };
    auto computeHashCb = [](void* raw) -> uint32_t {
        auto* c = static_cast<Ctx*>(raw);
        UniqueKey pipelineKey =
                c->sharedContext->caps()->makeGraphicsPipelineKey(c->pipelineDesc, c->renderPassDesc);
        return pipelineKey.hash();
    };
    auto formatLabelCb = [](void* raw) {
        auto* c = static_cast<Ctx*>(raw);
        c->label = GetPipelineLabel(c->sharedContext->caps(),
                                    c->sharedContext->shaderCodeDictionary(),
                                    c->renderPassDesc,
                                    c->renderStep,
                                    c->pipelineDesc.paintParamsID());
    };

    uint32_t computedHash = 0;
    bool ok = skia_rs_graphite_precompile_execute_get_label(
            true,
            uniqueHash != nullptr,
            &ctx,
            deserializeCb,
            hasStepCb,
            computeHashCb,
            formatLabelCb,
            &computedHash);
    if (!ok) {
        return "";
    }
    if (uniqueHash) {
        *uniqueHash = computedHash;
    }
    return ctx.label;
#else
    return "";
#endif
}

PrecompileContext::ExternalFormatResult PrecompileContext::containsExternalFormat(
        sk_sp<SkData> serializedPipelineKey) const {
#if defined(SK_ENABLE_PRECOMPILE)
    struct Ctx {
        SharedContext* sharedContext;
        SkData* keyData;
    };
    Ctx ctx{fSharedContext.get(), serializedPipelineKey.get()};
    auto checkCb = [](void* raw, bool* outHasExt) -> bool {
        auto* c = static_cast<Ctx*>(raw);
        return DataContainsExternalFormat(c->sharedContext->caps(),
                                          c->sharedContext->shaderCodeDictionary(),
                                          c->keyData,
                                          outHasExt);
    };
    int32_t res = skia_rs_graphite_precompile_execute_contains_ext_format(true, &ctx, checkCb);
    return static_cast<ExternalFormatResult>(res);
#else
    int32_t res = skia_rs_graphite_precompile_execute_contains_ext_format(false, nullptr, nullptr);
    return static_cast<ExternalFormatResult>(res);
#endif
}

// ============================================================================
// PublicPrecompile
// ============================================================================

#if defined(SK_ENABLE_PRECOMPILE)

namespace {

void compile_rust(SharedContext* sharedContext,
                  const KeyContext& keyContext,
                  UniquePaintParamsID uniqueID,
                  DrawTypeFlags drawTypes,
                  const RenderPassDesc& renderPassDesc,
                  bool withPrimitiveBlender,
                  Coverage coverage) {
    const RendererProvider* rendererProvider = sharedContext->rendererProvider();
    PipelineManager* pipelineManager = sharedContext->pipelineManager();

    const TextureFormat dsFormat = renderPassDesc.fDepthStencilAttachment.fFormat;
    const bool dsHasDepth = TextureFormatHasDepth(dsFormat);
    const bool dsHasStencil = TextureFormatHasStencil(dsFormat);
    const bool isSingleSampled = (renderPassDesc.fSampleCount == SampleCount::k1);

    for (const Renderer* r : rendererProvider->renderers()) {
        if (!skia_rs_graphite_precompile_renderer_matches_pass(
                    static_cast<uint16_t>(r->drawTypes()),
                    r->emitsPrimitiveColor(),
                    static_cast<int32_t>(r->coverage()),
                    r->requiresDepth(),
                    r->usesStencil(),
                    r->requiresMSAA(),
                    static_cast<uint16_t>(drawTypes),
                    withPrimitiveBlender,
                    static_cast<int32_t>(coverage),
                    dsHasDepth,
                    dsHasStencil,
                    isSingleSampled)) {
            continue;
        }

        for (auto&& s : r->steps()) {
            SkASSERT(!s->performsShading() || s->emitsPrimitiveColor() == withPrimitiveBlender);

            uint32_t rawPaintId = skia_rs_graphite_precompile_step_paint_id(
                    s->performsShading(),
                    uniqueID.asUInt(),
                    UniquePaintParamsID::Invalid().asUInt());
            UniquePaintParamsID paintID(rawPaintId);

            GraphicsPipelineHandle handle = pipelineManager->createHandle(
                    sharedContext,
                    keyContext.rtEffectDict(),
                    {s->renderStepID(), paintID},
                    renderPassDesc,
                    PipelineCreationFlags::kForPrecompilation);
            (void)handle;
        }
    }
}

} // anonymous namespace

void Precompile(PrecompileContext* precompileContext,
                const PaintOptions& options,
                DrawTypeFlags drawTypes,
                SkSpan<const RenderPassProperties> renderPassProperties) {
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
        if (!writeSwizzle.has_value()) {
            continue;
        }

        uint8_t loadOpsRaw[2] = {};
        size_t numLoadOps = skia_rs_graphite_precompile_compute_load_ops(
                rpp.fRequiresMSAA,
                caps->msaaRenderToSingleSampledSupport(),
                caps->loadOpAffectsMSAAPipelines(),
                loadOpsRaw);

        PrecompilePassStepFfi steps[9] = {};
        size_t numSteps = skia_rs_graphite_precompile_build_pass_plan(
                static_cast<uint16_t>(drawTypes),
                static_cast<int32_t>(rpp.fDSFlags),
                steps);

        for (size_t loadOpIndex = 0; loadOpIndex < numLoadOps; ++loadOpIndex) {
            const RenderPassDesc renderPassDesc = RenderPassDesc::Make(
                    caps,
                    info,
                    static_cast<LoadOp>(loadOpsRaw[loadOpIndex]),
                    StoreOp::kStore,
                    rpp.fDSFlags,
                    /* clearColor= */ {0.0f, 0.0f, 0.0f, 0.0f},
                    rpp.fRequiresMSAA,
                    *writeSwizzle,
                    caps->getDstReadStrategy());

            SkColorInfo ci(rpp.fDstCT, kPremul_SkAlphaType, rpp.fDstCS);

            PipelineDataGatherer gatherer(Layout::kMetal);
            PaintParamsKeyBuilder builder(dict);
            KeyContext keyContext(caps, &builder, &gatherer, dict, rtEffectDict, ci);

            for (size_t stepIdx = 0; stepIdx < numSteps; ++stepIdx) {
                const PrecompilePassStepFfi& step = steps[stepIdx];
                DrawTypeFlags stepDT = static_cast<DrawTypeFlags>(step.draw_types);
                Coverage stepCov = static_cast<Coverage>(step.coverage);

                switch (step.kind) {
                    case 0: // Standard
                    case 3: // LcdText
                    case 4: // DrawVertices
                        PrecompileCombinations(sharedContext,
                                               options,
                                               keyContext,
                                               stepDT,
                                               step.with_primitive_blender,
                                               stepCov,
                                               renderPassDesc);
                        break;

                    case 1: { // InverseCover
                        const RenderStep* renderStep = rendererProvider->lookup(
                                RenderStep::RenderStepID::kCoverBounds_InverseCover);
                        GraphicsPipelineHandle handle = pipelineManager->createHandle(
                                sharedContext,
                                keyContext.rtEffectDict(),
                                {renderStep->renderStepID(), UniquePaintParamsID::Invalid()},
                                renderPassDesc,
                                PipelineCreationFlags::kForPrecompilation);
                        (void)handle;
                        break;
                    }

                    case 2: { // BitmapTextColor
                        PaintOptions tmp = options;
                        tmp.setShaders({});
                        tmp.priv().setPrimitiveBlendMode(SkBlendMode::kDstIn);
                        PrecompileCombinations(sharedContext,
                                               tmp,
                                               keyContext,
                                               stepDT,
                                               step.with_primitive_blender,
                                               stepCov,
                                               renderPassDesc);
                        break;
                    }

                    case 5: { // DropShadowsAnalytic
                        PaintOptions newOptions;
                        newOptions.setBlendModes(SKSPAN_INIT_ONE(SkBlendMode::kSrcOver));
                        PrecompileCombinations(sharedContext,
                                               newOptions,
                                               keyContext,
                                               stepDT,
                                               step.with_primitive_blender,
                                               stepCov,
                                               renderPassDesc);
                        break;
                    }

                    case 6: { // DropShadowsGeometric
                        PaintOptions newOptions;
                        newOptions.setBlendModes(SKSPAN_INIT_ONE(SkBlendMode::kSrcOver));
                        sk_sp<PrecompileColorFilter> cf = PrecompileColorFilters::Compose(
                                {{PrecompileColorFilters::Blend(
                                        SKSPAN_INIT_ONE(SkBlendMode::kModulate))}},
                                {{PrecompileColorFiltersPriv::Gaussian()}});
                        newOptions.setColorFilters({{std::move(cf)}});
                        newOptions.priv().setPrimitiveBlendMode(SkBlendMode::kDst);
                        newOptions.priv().setSkipColorXform(true);
                        PrecompileCombinations(sharedContext,
                                               newOptions,
                                               keyContext,
                                               stepDT,
                                               step.with_primitive_blender,
                                               stepCov,
                                               renderPassDesc);
                        break;
                    }

                    default:
                        SkUNREACHABLE;
                }
            }
        }
    }
}

void PrecompileCombinations(SharedContext* sharedContext,
                            const PaintOptions& options,
                            const KeyContext& keyContext,
                            DrawTypeFlags drawTypes,
                            bool withPrimitiveBlender,
                            Coverage coverage,
                            const RenderPassDesc& renderPassDescIn) {
    if (drawTypes == DrawTypeFlags::kNone) {
        return;
    }

    options.priv().buildCombinations(
            keyContext,
            drawTypes,
            withPrimitiveBlender,
            coverage,
            renderPassDescIn,
            [sharedContext, &keyContext](UniquePaintParamsID uniqueID,
                                         DrawTypeFlags drawTypes,
                                         bool withPrimitiveBlender,
                                         Coverage coverage,
                                         const RenderPassDesc& renderPassDesc) {
                compile_rust(sharedContext,
                             keyContext,
                             uniqueID,
                             drawTypes,
                             renderPassDesc,
                             withPrimitiveBlender,
                             coverage);
            });
}

#endif // SK_ENABLE_PRECOMPILE

} // namespace skgpu::graphite
