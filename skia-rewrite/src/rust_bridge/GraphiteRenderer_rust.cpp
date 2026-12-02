/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.22 (`skia-rs-graphite-render`),
// covering:
//   - src/gpu/graphite/Renderer.cpp
//   - src/gpu/graphite/RendererProvider.cpp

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
#include <vector>

namespace {

struct RsUniformDesc {
    uint8_t ty;
    int32_t count;
};

struct RsRenderStepLayoutMetrics {
    uint8_t storage_buffer_stages;
    int32_t uniform_alignment;
    size_t static_data_stride;
    size_t append_data_stride;
    size_t storage_uniform_stride;
    size_t storage_uniform_alignment;
};

struct RsScissorQuery {
    uint32_t flags;
    bool reads_dst;
    bool is_inverted_shape;
    int32_t params_scissor[4];
    float draw_bounds[4];
    float transformed_shape_bounds[4];
    int32_t current_scissor[4];
    int32_t device_bounds[4];
    int32_t dst_copy_bounds[4];
};

struct RsCapsStrategyInfo {
    int32_t min_path_size_for_msaa;
    bool avoid_msaa;
    bool compute_support;
    bool vello_enabled;
    bool sparse_strips_enabled;
};

extern "C" {

void skia_rs_graphite_render_step_layout_metrics(
        uint8_t layout,
        uint32_t flags,
        const RsUniformDesc* uniforms,
        size_t uniform_count,
        const uint8_t* static_attr_types,
        size_t static_attr_count,
        const uint8_t* append_attr_types,
        size_t append_attr_count,
        const RsUniformDesc* storage_uniforms,
        size_t storage_uniform_count,
        RsRenderStepLayoutMetrics* out);

bool skia_rs_graphite_render_step_get_scissor(const RsScissorQuery* q, int32_t out_rect[4]);

uint32_t skia_rs_graphite_render_step_get_coverage(uint32_t flags);

const char* skia_rs_graphite_render_step_name(uint32_t id);

bool skia_rs_graphite_render_step_is_valid_id(uint32_t id);

bool skia_rs_graphite_render_provider_is_supported(uint32_t strategy,
                                                   const RsCapsStrategyInfo* caps);

uint32_t skia_rs_graphite_render_provider_choose_strategy(const RsCapsStrategyInfo* caps,
                                                          bool has_requested,
                                                          uint32_t requested_strategy);

uint8_t skia_rs_graphite_render_provider_select_layout(bool use_storage_buffers,
                                                       uint8_t storage_layout,
                                                       uint8_t uniform_layout);

bool skia_rs_graphite_render_provider_strategy_uses_vello(uint32_t strategy);

}  // extern "C"

RsCapsStrategyInfo make_caps_strategy_info(const skgpu::graphite::Caps* caps) {
    RsCapsStrategyInfo info{};
    info.min_path_size_for_msaa = caps->minPathSizeForMSAA();
    info.avoid_msaa = caps->avoidMSAA();
    info.compute_support = caps->computeSupport();
#if defined(SK_ENABLE_VELLO_SHADERS)
    info.vello_enabled = true;
#else
    info.vello_enabled = false;
#endif
#if defined(SK_ENABLE_SPARSE_STRIPS)
    info.sparse_strips_enabled = true;
#else
    info.sparse_strips_enabled = false;
#endif
    return info;
}

}  // namespace

namespace skgpu::graphite {

// Enum discriminant static_asserts
static_assert(static_cast<uint32_t>(Coverage::kNone) == 0);
static_assert(static_cast<uint32_t>(Coverage::kSingleChannel) == 1);
static_assert(static_cast<uint32_t>(Coverage::kLCD) == 2);
static_assert(static_cast<uint32_t>(RenderStep::RenderStepID::kInvalid) == 0);
static_assert(static_cast<uint32_t>(RenderStep::RenderStepID::kWideTile) == 30);
static_assert(RenderStep::kNumRenderSteps == 31);
static_assert(static_cast<uint32_t>(PathRendererStrategy::kTessellation) == 0);
static_assert(static_cast<uint32_t>(PathRendererStrategy::kCPUSparseStripsMSAA8) == 6);

// ============================================================================
// RenderStep
// ============================================================================

RenderStep::RenderStep(Layout layout,
                       RenderStepID renderStepID,
                       SkEnumBitMask<Flags> flags,
                       std::initializer_list<Uniform> uniforms,
                       PrimitiveType primitiveType,
                       StencilSettings stencilSettings,
                       SkSpan<const Attribute> staticAttrs,
                       SkSpan<const Attribute> appendAttrs,
                       SkSpan<const Uniform> storageUniforms,
                       SkSpan<const Varying> varyings)
        : fRenderStepID(renderStepID)
        , fFlags(flags)
        , fStorageBufferStages(PipelineStageFlags{})
        , fPrimitiveType(primitiveType)
        , fStencilSettings(stencilSettings)
        , fUniforms(uniforms)
        , fStaticAttrs(staticAttrs.begin(), staticAttrs.end())
        , fAppendAttrs(appendAttrs.begin(), appendAttrs.end())
        , fStorageUniforms(storageUniforms.begin(), storageUniforms.end())
        , fVaryings(varyings.begin(), varyings.end())
        , fUniformAlignment(0)
        , fStaticDataStride(0)
        , fAppendDataStride(0)
        , fStorageUniformStride(0)
        , fStorageUniformAlignment(1) {
    std::vector<RsUniformDesc> uDescs;
    uDescs.reserve(fUniforms.size());
    for (const auto& u : fUniforms) {
        uDescs.push_back({static_cast<uint8_t>(u.type()), u.count()});
    }

    std::vector<uint8_t> staticTypes;
    staticTypes.reserve(fStaticAttrs.size());
    for (const auto& a : fStaticAttrs) {
        staticTypes.push_back(static_cast<uint8_t>(a.cpuType()));
    }

    std::vector<uint8_t> appendTypes;
    appendTypes.reserve(fAppendAttrs.size());
    for (const auto& a : fAppendAttrs) {
        appendTypes.push_back(static_cast<uint8_t>(a.cpuType()));
    }

    std::vector<RsUniformDesc> suDescs;
    suDescs.reserve(fStorageUniforms.size());
    for (const auto& u : fStorageUniforms) {
        suDescs.push_back({static_cast<uint8_t>(u.type()), u.count()});
    }

    RsRenderStepLayoutMetrics metrics{};
    skia_rs_graphite_render_step_layout_metrics(
            static_cast<uint8_t>(layout),
            flags.value(),
            uDescs.data(),
            uDescs.size(),
            staticTypes.data(),
            staticTypes.size(),
            appendTypes.data(),
            appendTypes.size(),
            suDescs.data(),
            suDescs.size(),
            &metrics);

    fStorageBufferStages = static_cast<PipelineStageFlags>(metrics.storage_buffer_stages);
    fUniformAlignment = metrics.uniform_alignment;
    fStaticDataStride = metrics.static_data_stride;
    fAppendDataStride = metrics.append_data_stride;
    fStorageUniformStride = metrics.storage_uniform_stride;
    fStorageUniformAlignment = metrics.storage_uniform_alignment;

    SkASSERT(fStorageUniforms.empty() ||
             SkToBool(fStorageBufferStages & (PipelineStageFlags::kVertexShader |
                                              PipelineStageFlags::kFragmentShader)));
    SkASSERT(!(SkToBool(fFlags & Flags::kAllowsSelfIntersection) &&
               SkToBool(fFlags & Flags::kNoSelfIntersections)));
}

std::optional<SkIRect> RenderStep::getScissor(const DrawParams& params,
                                              SkIRect currentScissor,
                                              SkIRect deviceBounds,
                                              SkIRect dstCopyBounds) const {
    RsScissorQuery q{};
    q.flags = fFlags.value();
    q.reads_dst = params.readsDst();
    q.is_inverted_shape = params.geometry().isShape() && params.geometry().shape().inverted();
    const SkIRect ps = params.scissor();
    q.params_scissor[0] = ps.left();
    q.params_scissor[1] = ps.top();
    q.params_scissor[2] = ps.right();
    q.params_scissor[3] = ps.bottom();

    const Rect db = params.drawBounds();
    q.draw_bounds[0] = db.left();
    q.draw_bounds[1] = db.top();
    q.draw_bounds[2] = db.right();
    q.draw_bounds[3] = db.bot();

    const Rect tsb = params.transformedShapeBounds();
    q.transformed_shape_bounds[0] = tsb.left();
    q.transformed_shape_bounds[1] = tsb.top();
    q.transformed_shape_bounds[2] = tsb.right();
    q.transformed_shape_bounds[3] = tsb.bot();

    q.current_scissor[0] = currentScissor.left();
    q.current_scissor[1] = currentScissor.top();
    q.current_scissor[2] = currentScissor.right();
    q.current_scissor[3] = currentScissor.bottom();

    q.device_bounds[0] = deviceBounds.left();
    q.device_bounds[1] = deviceBounds.top();
    q.device_bounds[2] = deviceBounds.right();
    q.device_bounds[3] = deviceBounds.bottom();

    q.dst_copy_bounds[0] = dstCopyBounds.left();
    q.dst_copy_bounds[1] = dstCopyBounds.top();
    q.dst_copy_bounds[2] = dstCopyBounds.right();
    q.dst_copy_bounds[3] = dstCopyBounds.bottom();

    int32_t out[4] = {};
    if (skia_rs_graphite_render_step_get_scissor(&q, out)) {
        return SkIRect::MakeLTRB(out[0], out[1], out[2], out[3]);
    }
    return {};
}

Coverage RenderStep::GetCoverage(SkEnumBitMask<Flags> flags) {
    return static_cast<Coverage>(skia_rs_graphite_render_step_get_coverage(flags.value()));
}

const char* RenderStep::RenderStepName(RenderStepID id) {
    return skia_rs_graphite_render_step_name(static_cast<uint32_t>(id));
}

bool RenderStep::IsValidRenderStepID(uint32_t renderStepID) {
    return skia_rs_graphite_render_step_is_valid_id(renderStepID);
}

// ============================================================================
// RendererProvider
// ============================================================================

bool RendererProvider::IsSupported(PathRendererStrategy strategy, const Caps* caps) {
    RsCapsStrategyInfo info = make_caps_strategy_info(caps);
    return skia_rs_graphite_render_provider_is_supported(static_cast<uint32_t>(strategy), &info);
}

RendererProvider::~RendererProvider() = default;

RendererProvider::RendererProvider(const Caps* caps, StaticBufferManager* bufferManager) {
    RsCapsStrategyInfo info = make_caps_strategy_info(caps);
    bool hasRequested = false;
    uint32_t requested = 0;
#if defined(GPU_TEST_UTILS)
    if (caps->requestedPathRendererStrategy().has_value()) {
        hasRequested = true;
        requested = static_cast<uint32_t>(*caps->requestedPathRendererStrategy());
    }
#endif
    fStrategy = static_cast<PathRendererStrategy>(
            skia_rs_graphite_render_provider_choose_strategy(&info, hasRequested, requested));
    SkASSERT(IsSupported(fStrategy, caps));

    const bool infinitySupport = caps->shaderCaps()->fInfinitySupport;
    const bool useStorageBuffers = caps->storageBufferSupport();
    const auto& bindingReq = caps->resourceBindingRequirements();
    auto layout = static_cast<Layout>(skia_rs_graphite_render_provider_select_layout(
            useStorageBuffers,
            static_cast<uint8_t>(bindingReq.fStorageBufferLayout),
            static_cast<uint8_t>(bindingReq.fUniformBufferLayout)));

    auto initFromStep = [&](Renderer* renderer,
                            std::unique_ptr<RenderStep> singleStep,
                            DrawTypeFlags drawTypes) {
        std::string name = "SingleStep[";
        name += singleStep->name();
        name += "]";
        this->initRenderer(renderer, name, drawTypes, this->assumeOwnership(std::move(singleStep)));
    };

    initFromStep(&fConvexTessellatedWedges,
                 TessellateWedgesRenderStep::ConvexFill(layout, infinitySupport, bufferManager),
                 DrawTypeFlags::kNonSimpleShape);
    initFromStep(&fCoverageMask,
                 std::make_unique<CoverageMaskRenderStep>(layout),
                 static_cast<DrawTypeFlags>((int) DrawTypeFlags::kNonSimpleShape |
                                            (int) InternalDrawTypeFlags::kCoverageMask));

    static constexpr struct {
        skgpu::MaskFormat fFormat;
        DrawTypeFlags     fDrawType;
    } kBitmapTextVariants[] = {
        { skgpu::MaskFormat::kA8,   DrawTypeFlags::kBitmapText_Mask  },
        { skgpu::MaskFormat::kA565, DrawTypeFlags::kBitmapText_LCD   },
        { skgpu::MaskFormat::kARGB, DrawTypeFlags::kBitmapText_Color }
    };

    for (auto textVariant : kBitmapTextVariants) {
        initFromStep(SK_UNSAFE_TODO(&fBitmapText[int(textVariant.fFormat)]),
                     std::make_unique<BitmapTextRenderStep>(layout, textVariant.fFormat),
                     textVariant.fDrawType);
    }

    initFromStep(&fSDFText[/*lcd=*/true],
                 std::make_unique<SDFTextLCDRenderStep>(layout),
                 DrawTypeFlags::kSDFText_LCD);
    initFromStep(&fSDFText[/*lcd=*/false],
                 std::make_unique<SDFTextRenderStep>(layout),
                 DrawTypeFlags::kSDFText);

    initFromStep(&fAnalyticRRect,
                 std::make_unique<AnalyticRRectRenderStep>(layout, bufferManager),
                 DrawTypeFlags::kAnalyticRRect);
    initFromStep(&fPerEdgeAAQuad,
                 std::make_unique<PerEdgeAAQuadRenderStep>(layout, bufferManager),
                 DrawTypeFlags::kPerEdgeAAQuad);
    initFromStep(&fNonAABoundsFill,
                 CoverBoundsRenderStep::NonAAInnerFill(layout),
                 DrawTypeFlags::kNonAAFillRect);
    initFromStep(&fCircularArc,
                 std::make_unique<CircularArcRenderStep>(layout, bufferManager),
                 DrawTypeFlags::kCircularArc);
    initFromStep(&fAnalyticBlur,
                 std::make_unique<AnalyticBlurRenderStep>(layout),
                 DrawTypeFlags::kDropShadows);
    initFromStep(&fAnalyticRRectBlur,
                 std::make_unique<AnalyticRRectBlurRenderStep>(layout, bufferManager),
                 DrawTypeFlags::kDropShadows);

    for (bool color : {false, true}) {
        for (bool texCoords : {false, true}) {
            DrawTypeFlags dtFlags = DrawTypeFlags::kDrawVertices;
            if (color && !texCoords) {
                dtFlags = static_cast<DrawTypeFlags>(dtFlags | DrawTypeFlags::kDropShadows);
            }

            int index = 2 * color + texCoords;
            initFromStep(SK_UNSAFE_TODO(&fVertices[index]),
                         std::make_unique<VerticesRenderStep>(layout, color, texCoords),
                         dtFlags);
        }
    }

    initFromStep(&fMesh, std::make_unique<MeshRenderStep>(layout), DrawTypeFlags::kDrawMesh);

    auto coverFill = CoverBoundsRenderStep::StencilCover(layout, /*inverseFill=*/false);
    auto coverInverse = CoverBoundsRenderStep::StencilCover(layout, /*inverseFill=*/true);
    auto stencilStroke = TessellateStrokesRenderStep::StencilOnly(layout, infinitySupport);

    for (bool evenOdd : {false, true}) {
        auto stencilFan = std::make_unique<MiddleOutFanRenderStep>(layout, evenOdd);
        auto stencilCurve = std::make_unique<TessellateCurvesRenderStep>(
                layout, evenOdd, infinitySupport, bufferManager);
        auto stencilWedge = TessellateWedgesRenderStep::StencilFill(
                layout, evenOdd, infinitySupport, bufferManager);

        for (bool inverse : {false, true}) {
            static const char* kTessVariants[4] =
                    {"[winding]", "[evenodd]", "[inverse-winding]", "[inverse-evenodd]"};

            int index = 2 * inverse + evenOdd;
            std::string variant = SK_UNSAFE_TODO(kTessVariants[index]);

            const RenderStep* coverStep = inverse ? coverInverse.get() : coverFill.get();
            this->initRenderer(SK_UNSAFE_TODO(&fStencilTessellatedCurves[index]),
                               "StencilTessellatedCurvesAndTris" + variant,
                               DrawTypeFlags::kNonSimpleShape,
                               stencilFan.get(),
                               stencilCurve.get(),
                               coverStep);

            this->initRenderer(SK_UNSAFE_TODO(&fStencilTessellatedWedges[index]),
                               "StencilTessellatedWedges" + variant,
                               DrawTypeFlags::kNonSimpleShape,
                               stencilWedge.get(),
                               coverStep);

            this->initRenderer(SK_UNSAFE_TODO(&fStrokeAndFillTessellatedCurves[index]),
                               "StrokeAndFillTessellatedCurvesAndTris" + variant,
                               DrawTypeFlags::kNonSimpleShape,
                               stencilFan.get(),
                               stencilCurve.get(),
                               stencilStroke.get(),
                               coverStep);

            this->initRenderer(SK_UNSAFE_TODO(&fStrokeAndFillTessellatedWedges[index]),
                               "StrokeAndFillTessellatedWedges" + variant,
                               DrawTypeFlags::kNonSimpleShape,
                               stencilWedge.get(),
                               stencilStroke.get(),
                               coverStep);
        }

        this->assumeOwnership(std::move(stencilFan));
        this->assumeOwnership(std::move(stencilCurve));
        this->assumeOwnership(std::move(stencilWedge));
    }

    initFromStep(&fTessellatedStrokes[/*inverseFill=*/false],
                 TessellateStrokesRenderStep::Regular(layout, infinitySupport),
                 DrawTypeFlags::kNonSimpleShape);
    this->initRenderer(&fTessellatedStrokes[/*inverseFill=*/true],
                       "TessellatedStrokesInverseFill",
                       DrawTypeFlags::kNonSimpleShape,
                       stencilStroke.get(),
                       coverInverse.get());

    this->assumeOwnership(std::move(coverInverse));
    this->assumeOwnership(std::move(coverFill));
    this->assumeOwnership(std::move(stencilStroke));

#if defined(SK_ENABLE_SPARSE_STRIPS)
    {
        initFromStep(&fSparseStrips[0],
                     std::make_unique<EndCapRenderStep>(layout),
                     DrawTypeFlags::kSparseStrips);
        initFromStep(&fSparseStrips[1],
                     std::make_unique<WideTileRenderStep>(layout),
                     DrawTypeFlags::kSparseStrips);
    }
#endif

#ifdef SK_ENABLE_VELLO_SHADERS
    if (skia_rs_graphite_render_provider_strategy_uses_vello(static_cast<uint32_t>(fStrategy))) {
        fVelloRenderer = std::make_unique<VelloRenderer>(caps);
    }
#endif
}

}  // namespace skgpu::graphite
