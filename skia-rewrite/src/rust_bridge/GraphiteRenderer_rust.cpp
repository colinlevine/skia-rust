/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-render` (Renderer, RenderStep, RendererProvider).

#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/RendererProvider.h"

#include "include/core/SkPathTypes.h"
#include "include/core/SkVertices.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/InternalDrawTypeFlags.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/gpu/graphite/render/AnalyticBlurRenderStep.h"
#include "src/gpu/graphite/render/AnalyticRRectBlurRenderStep.h"
#include "src/gpu/graphite/render/AnalyticRRectRenderStep.h"
#include "src/gpu/graphite/render/BitmapTextRenderStep.h"
#include "src/gpu/graphite/render/CircularArcRenderStep.h"
#include "src/gpu/graphite/render/CommonDepthStencilSettings.h"
#include "src/gpu/graphite/render/CoverBoundsRenderStep.h"
#include "src/gpu/graphite/render/CoverageMaskRenderStep.h"
#include "src/gpu/graphite/render/MeshRenderStep.h"
#include "src/gpu/graphite/render/MiddleOutFanRenderStep.h"
#include "src/gpu/graphite/render/PerEdgeAAQuadRenderStep.h"
#include "src/gpu/graphite/render/SDFTextLCDRenderStep.h"
#include "src/gpu/graphite/render/SDFTextRenderStep.h"
#include "src/gpu/graphite/render/TessellateCurvesRenderStep.h"
#include "src/gpu/graphite/render/TessellateStrokesRenderStep.h"
#include "src/gpu/graphite/render/TessellateWedgesRenderStep.h"
#include "src/gpu/graphite/render/VerticesRenderStep.h"
#include "src/rust_bridge/gen/skia_rs_graphite_render.h"
#include "src/sksl/SkSLUtil.h"
#ifdef SK_ENABLE_VELLO_SHADERS
#include "src/gpu/graphite/compute/VelloRenderer.h"
#endif
#if defined(SK_ENABLE_SPARSE_STRIPS)
#include "src/gpu/graphite/render/EndCapRenderStep.h"
#include "src/gpu/graphite/render/WideTileRenderStep.h"
#endif

#include <cstddef>
#include <cstdint>

namespace {

FfiCapsStrategyInfo make_caps_strategy_info(const skgpu::graphite::Caps* caps) {
    return {static_cast<int32_t>(caps->minPathSizeForMSAA()), caps->avoidMSAA(), caps->computeSupport(),
#if defined(SK_ENABLE_VELLO_SHADERS)
            true,
#else
            false,
#endif
#if defined(SK_ENABLE_SPARSE_STRIPS)
            true,
#else
            false,
#endif
    };
}

}  // namespace

namespace skgpu::graphite {

static_assert(static_cast<uint32_t>(Coverage::kNone) == 0 && static_cast<uint32_t>(Coverage::kLCD) == 2);
static_assert(static_cast<uint32_t>(RenderStep::RenderStepID::kInvalid) == 0 &&
              static_cast<uint32_t>(RenderStep::RenderStepID::kWideTile) == 30 &&
              RenderStep::kNumRenderSteps == 31);
static_assert(static_cast<uint32_t>(PathRendererStrategy::kTessellation) == 0 &&
              static_cast<uint32_t>(PathRendererStrategy::kCPUSparseStripsMSAA8) == 6);

// ============================================================================
// RenderStep
// ============================================================================

RenderStep::RenderStep(Layout layout, RenderStepID renderStepID, SkEnumBitMask<Flags> flags,
                       std::initializer_list<Uniform> uniforms, PrimitiveType primitiveType,
                       StencilSettings stencilSettings, SkSpan<const Attribute> staticAttrs,
                       SkSpan<const Attribute> appendAttrs, SkSpan<const Uniform> storageUniforms,
                       SkSpan<const Varying> varyings)
        : fRenderStepID(renderStepID), fFlags(flags), fStorageBufferStages(PipelineStageFlags{})
        , fPrimitiveType(primitiveType), fStencilSettings(stencilSettings), fUniforms(uniforms)
        , fStaticAttrs(staticAttrs.begin(), staticAttrs.end())
        , fAppendAttrs(appendAttrs.begin(), appendAttrs.end())
        , fStorageUniforms(storageUniforms.begin(), storageUniforms.end())
        , fVaryings(varyings.begin(), varyings.end())
        , fUniformAlignment(0), fStaticDataStride(0), fAppendDataStride(0)
        , fStorageUniformStride(0), fStorageUniformAlignment(1) {
    skia_private::STArray<16, FfiUniformDesc> uDescs, suDescs;
    skia_private::STArray<16, uint8_t> staticTypes, appendTypes;
    for (const auto& u : fUniforms) { uDescs.push_back({static_cast<uint8_t>(u.type()), u.count()}); }
    for (const auto& a : fStaticAttrs) { staticTypes.push_back(static_cast<uint8_t>(a.cpuType())); }
    for (const auto& a : fAppendAttrs) { appendTypes.push_back(static_cast<uint8_t>(a.cpuType())); }
    for (const auto& u : fStorageUniforms) { suDescs.push_back({static_cast<uint8_t>(u.type()), u.count()}); }

    FfiRenderStepLayoutMetrics m = skia_rs_graphite_render_step_layout_metrics(
            static_cast<uint8_t>(layout), flags.value(),
            uDescs.data(), uDescs.size(), staticTypes.data(), staticTypes.size(),
            appendTypes.data(), appendTypes.size(), suDescs.data(), suDescs.size());

    fStorageBufferStages = static_cast<PipelineStageFlags>(m.storage_buffer_stages);
    fUniformAlignment = m.uniform_alignment;
    fStaticDataStride = m.static_data_stride;
    fAppendDataStride = m.append_data_stride;
    fStorageUniformStride = m.storage_uniform_stride;
    fStorageUniformAlignment = m.storage_uniform_alignment;

    SkASSERT(fStorageUniforms.empty() ||
             SkToBool(fStorageBufferStages & (PipelineStageFlags::kVertexShader | PipelineStageFlags::kFragmentShader)));
    SkASSERT(!(SkToBool(fFlags & Flags::kAllowsSelfIntersection) && SkToBool(fFlags & Flags::kNoSelfIntersections)));
}

std::optional<SkIRect> RenderStep::getScissor(const DrawParams& params, SkIRect currentScissor,
                                              SkIRect deviceBounds, SkIRect dstCopyBounds) const {
    const SkIRect ps = params.scissor();
    const Rect db = params.drawBounds(), tsb = params.transformedShapeBounds();
    FfiScissorQuery q{
            fFlags.value(), params.readsDst(),
            params.geometry().isShape() && params.geometry().shape().inverted(),
            {ps.left(), ps.top(), ps.right(), ps.bottom()},
            {db.left(), db.top(), db.right(), db.bot()},
            {tsb.left(), tsb.top(), tsb.right(), tsb.bot()},
            {currentScissor.left(), currentScissor.top(), currentScissor.right(), currentScissor.bottom()},
            {deviceBounds.left(), deviceBounds.top(), deviceBounds.right(), deviceBounds.bottom()},
            {dstCopyBounds.left(), dstCopyBounds.top(), dstCopyBounds.right(), dstCopyBounds.bottom()},
    };
    int32_t out[4] = {};
    return skia_rs_graphite_render_step_get_scissor(&q, &out)
            ? std::optional<SkIRect>(SkIRect::MakeLTRB(out[0], out[1], out[2], out[3])) : std::nullopt;
}

Coverage RenderStep::GetCoverage(SkEnumBitMask<Flags> flags) {
    return static_cast<Coverage>(skia_rs_graphite_render_step_get_coverage(flags.value()));
}
const char* RenderStep::RenderStepName(RenderStepID id) {
    return skia_rs_graphite_render_step_name(static_cast<uint32_t>(id));
}
bool RenderStep::IsValidRenderStepID(uint32_t id) { return skia_rs_graphite_render_step_is_valid_id(id); }

// ============================================================================
// RendererProvider
// ============================================================================

bool RendererProvider::IsSupported(PathRendererStrategy strategy, const Caps* caps) {
    FfiCapsStrategyInfo info = make_caps_strategy_info(caps);
    return skia_rs_graphite_render_provider_is_supported(static_cast<uint32_t>(strategy), &info);
}

RendererProvider::~RendererProvider() = default;

RendererProvider::RendererProvider(const Caps* caps, StaticBufferManager* bm) {
    FfiCapsStrategyInfo info = make_caps_strategy_info(caps);
    bool hasReq = false;
    uint32_t req = 0;
#if defined(GPU_TEST_UTILS)
    if (caps->requestedPathRendererStrategy().has_value()) {
        hasReq = true;
        req = static_cast<uint32_t>(*caps->requestedPathRendererStrategy());
    }
#endif
    fStrategy = static_cast<PathRendererStrategy>(
            skia_rs_graphite_render_provider_choose_strategy(&info, hasReq, req));
    SkASSERT(IsSupported(fStrategy, caps));

    const bool inf = caps->shaderCaps()->fInfinitySupport;
    const auto& reqs = caps->resourceBindingRequirements();
    auto layout = static_cast<Layout>(skia_rs_graphite_render_provider_select_layout(
            caps->storageBufferSupport(), static_cast<uint8_t>(reqs.fStorageBufferLayout),
            static_cast<uint8_t>(reqs.fUniformBufferLayout)));

    auto initFromStep = [&](Renderer* r, std::unique_ptr<RenderStep> step, DrawTypeFlags dt) {
        std::string name = std::string("SingleStep[") + step->name() + "]";
        this->initRenderer(r, name, dt, this->assumeOwnership(std::move(step)));
    };

    initFromStep(&fConvexTessellatedWedges, TessellateWedgesRenderStep::ConvexFill(layout, inf, bm), DrawTypeFlags::kNonSimpleShape);
    initFromStep(&fCoverageMask, std::make_unique<CoverageMaskRenderStep>(layout),
                 static_cast<DrawTypeFlags>((int)DrawTypeFlags::kNonSimpleShape | (int)InternalDrawTypeFlags::kCoverageMask));

    static constexpr struct { skgpu::MaskFormat fmt; DrawTypeFlags dt; } kTextVars[] = {
            {skgpu::MaskFormat::kA8, DrawTypeFlags::kBitmapText_Mask},
            {skgpu::MaskFormat::kA565, DrawTypeFlags::kBitmapText_LCD},
            {skgpu::MaskFormat::kARGB, DrawTypeFlags::kBitmapText_Color}};
    for (auto v : kTextVars) {
        initFromStep(SK_UNSAFE_TODO(&fBitmapText[int(v.fmt)]),
                     std::make_unique<BitmapTextRenderStep>(layout, v.fmt), v.dt);
    }

    initFromStep(&fSDFText[true], std::make_unique<SDFTextLCDRenderStep>(layout), DrawTypeFlags::kSDFText_LCD);
    initFromStep(&fSDFText[false], std::make_unique<SDFTextRenderStep>(layout), DrawTypeFlags::kSDFText);
    initFromStep(&fAnalyticRRect, std::make_unique<AnalyticRRectRenderStep>(layout, bm), DrawTypeFlags::kAnalyticRRect);
    initFromStep(&fPerEdgeAAQuad, std::make_unique<PerEdgeAAQuadRenderStep>(layout, bm), DrawTypeFlags::kPerEdgeAAQuad);
    initFromStep(&fNonAABoundsFill, CoverBoundsRenderStep::NonAAInnerFill(layout), DrawTypeFlags::kNonAAFillRect);
    initFromStep(&fCircularArc, std::make_unique<CircularArcRenderStep>(layout, bm), DrawTypeFlags::kCircularArc);
    initFromStep(&fAnalyticBlur, std::make_unique<AnalyticBlurRenderStep>(layout), DrawTypeFlags::kDropShadows);
    initFromStep(&fAnalyticRRectBlur, std::make_unique<AnalyticRRectBlurRenderStep>(layout, bm), DrawTypeFlags::kDropShadows);

    for (bool color : {false, true}) {
        for (bool tex : {false, true}) {
            DrawTypeFlags dt = DrawTypeFlags::kDrawVertices;
            if (color && !tex) { dt = static_cast<DrawTypeFlags>(dt | DrawTypeFlags::kDropShadows); }
            initFromStep(SK_UNSAFE_TODO(&fVertices[2 * color + tex]),
                         std::make_unique<VerticesRenderStep>(layout, color, tex), dt);
        }
    }
    initFromStep(&fMesh, std::make_unique<MeshRenderStep>(layout), DrawTypeFlags::kDrawMesh);

    auto coverFill = CoverBoundsRenderStep::StencilCover(layout, false);
    auto coverInv = CoverBoundsRenderStep::StencilCover(layout, true);
    auto stencilStroke = TessellateStrokesRenderStep::StencilOnly(layout, inf);
    static const char* kVars[4] = {"[winding]", "[evenodd]", "[inverse-winding]", "[inverse-evenodd]"};
    for (bool eo : {false, true}) {
        auto fan = std::make_unique<MiddleOutFanRenderStep>(layout, eo);
        auto curve = std::make_unique<TessellateCurvesRenderStep>(layout, eo, inf, bm);
        auto wedge = TessellateWedgesRenderStep::StencilFill(layout, eo, inf, bm);
        for (bool inv : {false, true}) {
            int idx = 2 * inv + eo;
            std::string v = SK_UNSAFE_TODO(kVars[idx]);
            const RenderStep* cov = inv ? coverInv.get() : coverFill.get();
            this->initRenderer(SK_UNSAFE_TODO(&fStencilTessellatedCurves[idx]), "StencilTessellatedCurvesAndTris" + v,
                               DrawTypeFlags::kNonSimpleShape, fan.get(), curve.get(), cov);
            this->initRenderer(SK_UNSAFE_TODO(&fStencilTessellatedWedges[idx]), "StencilTessellatedWedges" + v,
                               DrawTypeFlags::kNonSimpleShape, wedge.get(), cov);
            this->initRenderer(SK_UNSAFE_TODO(&fStrokeAndFillTessellatedCurves[idx]), "StrokeAndFillTessellatedCurvesAndTris" + v,
                               DrawTypeFlags::kNonSimpleShape, fan.get(), curve.get(), stencilStroke.get(), cov);
            this->initRenderer(SK_UNSAFE_TODO(&fStrokeAndFillTessellatedWedges[idx]), "StrokeAndFillTessellatedWedges" + v,
                               DrawTypeFlags::kNonSimpleShape, wedge.get(), stencilStroke.get(), cov);
        }
        this->assumeOwnership(std::move(fan));
        this->assumeOwnership(std::move(curve));
        this->assumeOwnership(std::move(wedge));
    }

    initFromStep(&fTessellatedStrokes[false], TessellateStrokesRenderStep::Regular(layout, inf), DrawTypeFlags::kNonSimpleShape);
    this->initRenderer(&fTessellatedStrokes[true], "TessellatedStrokesInverseFill",
                       DrawTypeFlags::kNonSimpleShape, stencilStroke.get(), coverInv.get());
    this->assumeOwnership(std::move(coverInv));
    this->assumeOwnership(std::move(coverFill));
    this->assumeOwnership(std::move(stencilStroke));

#if defined(SK_ENABLE_SPARSE_STRIPS)
    initFromStep(&fSparseStrips[0], std::make_unique<EndCapRenderStep>(layout), DrawTypeFlags::kSparseStrips);
    initFromStep(&fSparseStrips[1], std::make_unique<WideTileRenderStep>(layout), DrawTypeFlags::kSparseStrips);
#endif
#ifdef SK_ENABLE_VELLO_SHADERS
    if (skia_rs_graphite_render_provider_strategy_uses_vello(static_cast<uint32_t>(fStrategy))) {
        fVelloRenderer = std::make_unique<VelloRenderer>(caps);
    }
#endif
}

}  // namespace skgpu::graphite
