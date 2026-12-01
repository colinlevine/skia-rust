/*
 * Safe Rust bridge for Phase 4A.10 (`skia-rs-ganesh-ops-path`):
 *   - src/gpu/ganesh/PathRenderer.cpp
 *   - src/gpu/ganesh/PathRendererChain.cpp
 *   - src/gpu/ganesh/GrDrawOpTest.cpp
 *   - src/gpu/ganesh/ops/DashLinePathRenderer.cpp
 *   - src/gpu/ganesh/ops/SoftwarePathRenderer.cpp
 *   - src/gpu/ganesh/ops/TriangulatingPathRenderer.cpp
 */

#include "src/gpu/ganesh/PathRenderer.h"
#include "src/gpu/ganesh/PathRendererChain.h"
#include "src/gpu/ganesh/GrDrawOpTest.h"
#include "src/gpu/ganesh/ops/DashLinePathRenderer.h"
#include "src/gpu/ganesh/ops/SoftwarePathRenderer.h"
#include "src/gpu/ganesh/ops/TriangulatingPathRenderer.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkData.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkIDChangeListener.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrContext_Base.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkColorData.h"
#include "src/core/SkMessageBus.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTaskGroup.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrAuditTrail.h"
#include "src/gpu/ganesh/GrBaseContextPriv.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClip.h"
#include "src/gpu/ganesh/GrDefaultGeoProcFactory.h"
#include "src/gpu/ganesh/GrDeferredProxyUploader.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrEagerVertexAllocator.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSWMaskHelper.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrTextureProxyPriv.h"
#include "src/gpu/ganesh/GrThreadSafeCache.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/geometry/GrAATriangulator.h"
#include "src/gpu/ganesh/geometry/GrPathUtils.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/geometry/GrTriangulator.h"
#include "src/gpu/ganesh/ops/AAConvexPathRenderer.h"
#include "src/gpu/ganesh/ops/AAHairLinePathRenderer.h"
#include "src/gpu/ganesh/ops/AALinearizingConvexPathRenderer.h"
#include "src/gpu/ganesh/ops/AtlasPathRenderer.h"
#include "src/gpu/ganesh/ops/DashOp.h"
#include "src/gpu/ganesh/ops/DefaultPathRenderer.h"
#include "src/gpu/ganesh/ops/GrMeshDrawOp.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelperWithStencil.h"
#include "src/gpu/ganesh/ops/SmallPathRenderer.h"
#include "src/gpu/ganesh/ops/TessellationPathRenderer.h"

#if defined(GPU_TEST_UTILS)
#include "src/core/SkRandom.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#endif

#include <array>
#include <cstdint>
#include <cstring>
#include <memory>
#include <utility>

namespace {

struct FfiChainSelectionState {
    uint32_t min_stencil;
    int32_t best_index;
    uint32_t best_stencil_support;
    bool rejected_early;
};

struct FfiTessInfo {
    int32_t num_vertices;
    bool is_linear;
    float tolerance;
};

}  // namespace

extern "C" {

void skia_rs_ganesh_ops_path_get_path_dev_bounds(
        const SkRect* path_bounds, bool is_inverse_fill, SkISize dev_size,
        const float* m9, SkRect* out_bounds);

size_t skia_rs_ganesh_ops_path_build_chain_order(
        uint32_t gpu_path_renderers_mask, bool atlas_supported,
        bool tessellation_supported, bool optimize_size,
        uint32_t* out_kinds, size_t out_capacity);

void skia_rs_ganesh_ops_path_chain_select_init(
        uint32_t draw_type, bool is_simple_fill, FfiChainSelectionState* out_state);

bool skia_rs_ganesh_ops_path_chain_select_consider(
        FfiChainSelectionState* state, int32_t index, uint32_t can_draw, uint32_t support);

uint32_t skia_rs_ganesh_ops_path_select_random_stencil(
        bool avoid_stencil_buffers, uint32_t random_u);

uint32_t skia_rs_ganesh_ops_path_dash_line_can_draw(
        bool is_dashed, bool is_line, bool can_draw_dash_line);

uint32_t skia_rs_ganesh_ops_path_dash_line_aa_mode(uint32_t aa_type);

uint32_t skia_rs_ganesh_ops_path_software_can_draw(
        bool style_applies, bool has_proxy_provider, uint32_t aa_type);

bool skia_rs_ganesh_ops_path_software_shape_and_clip_bounds(
        const SkRect* shape_bounds, const float* m9, const SkIRect* dev_clip_bounds,
        SkIRect* out_unclipped, SkIRect* out_clipped);

size_t skia_rs_ganesh_ops_path_software_inv_outer_rects(
        const SkIRect* dev_clip_bounds, const SkIRect* dev_path_bounds, SkRect* out_rects);

bool skia_rs_ganesh_ops_path_software_mask_draw_plan(
        const float* view_m9, const SkIRect* dev_rect,
        float* out_invert_m9, SkRect* out_dst_rect, float* out_mask_m9, SkRect* out_mask_subset);

bool skia_rs_ganesh_ops_path_software_decide_cache(
        bool allow_caching, bool inverse_filled, bool preserves_axis_alignment,
        bool has_unstyled_key, uint32_t aa_type,
        const SkIRect* unclipped, const SkIRect* clipped, int32_t max_texture_size,
        SkIRect* out_bounds_for_mask);

void skia_rs_ganesh_ops_path_software_mask_key_header(
        const SkIRect* bounds_for_mask, const float* view_m9,
        bool is_simple_hairline, uint32_t stroke_cap, bool android_framework,
        uint32_t* out_words7);

uint32_t skia_rs_ganesh_ops_path_triangulating_can_draw(
        bool is_dynamic_msaa, bool is_simple_fill, bool known_to_be_convex,
        int32_t verb_count, int32_t max_verb_count, uint32_t aa_type, bool has_unstyled_key);

bool skia_rs_ganesh_ops_path_triangulating_cache_match(const FfiTessInfo* info, float tol);

bool skia_rs_ganesh_ops_path_triangulating_is_newer_better(
        const FfiTessInfo* incumbent, const FfiTessInfo* challenger);

void skia_rs_ganesh_ops_path_triangulating_op_bounds(
        const SkRect* shape_bounds, const float* view_m9, bool inverse_filled,
        const SkIRect* dev_clip_bounds, SkRect* out_bounds);

bool skia_rs_ganesh_ops_path_triangulating_local_clip(
        const float* view_m9, const SkIRect* dev_clip_bounds, SkRect* out_local_clip);

void skia_rs_ganesh_ops_path_triangulating_key_clip_words(
        bool inverse_fill, const SkIRect* dev_clip_bounds, uint32_t* out_words4);

}  // extern "C"

// ============================================================================
// 1. PathRenderer.cpp
// ============================================================================

namespace skgpu::ganesh {

#ifdef SK_DEBUG
void PathRenderer::StencilPathArgs::validate() const {
    SkASSERT(fContext);
    SkASSERT(fSurfaceDrawContext);
    SkASSERT(fClipConservativeBounds);
    SkASSERT(fViewMatrix);
    SkASSERT(fShape);
    SkASSERT(fShape->style().isSimpleFill());
    SkPath path = fShape->asPath();
    SkASSERT(!path.isInverseFillType());
}
#endif

PathRenderer::StencilSupport PathRenderer::getStencilSupport(const GrStyledShape& shape) const {
    SkDEBUGCODE(SkPath path = shape.asPath();)
    SkASSERT(shape.style().isSimpleFill());
    SkASSERT(!path.isInverseFillType());
    return this->onGetStencilSupport(shape);
}

bool PathRenderer::drawPath(const DrawPathArgs& args) {
#ifdef SK_DEBUG
    args.validate();
    CanDrawPathArgs canArgs;
    canArgs.fCaps = args.fContext->priv().caps();
    canArgs.fProxy = args.fSurfaceDrawContext->asRenderTargetProxy();
    canArgs.fClipConservativeBounds = args.fClipConservativeBounds;
    canArgs.fViewMatrix = args.fViewMatrix;
    canArgs.fShape = args.fShape;
    canArgs.fPaint = &args.fPaint;
    canArgs.fSurfaceProps = &args.fSurfaceDrawContext->surfaceProps();
    canArgs.fAAType = args.fAAType;
    canArgs.validate();

    canArgs.fHasUserStencilSettings = !args.fUserStencilSettings->isUnused();
    SkASSERT(CanDrawPath::kNo != this->canDrawPath(canArgs));
    if (!args.fUserStencilSettings->isUnused()) {
        SkPath path = args.fShape->asPath();
        SkASSERT(args.fShape->style().isSimpleFill());
        SkASSERT(kNoRestriction_StencilSupport == this->getStencilSupport(*args.fShape));
    }
#endif
    return this->onDrawPath(args);
}

void PathRenderer::GetPathDevBounds(const SkPath& path,
                                    SkISize devSize,
                                    const SkMatrix& matrix,
                                    SkRect* bounds) {
    float m9[9];
    matrix.get9(m9);
    SkRect pathBounds = path.getBounds();
    skia_rs_ganesh_ops_path_get_path_dev_bounds(
            &pathBounds, path.isInverseFillType(), devSize, m9, bounds);
}

void PathRenderer::onStencilPath(const StencilPathArgs& args) {
    static constexpr GrUserStencilSettings kIncrementStencil(
            GrUserStencilSettings::StaticInit<
                    0xffff,
                    GrUserStencilTest::kAlways,
                    0xffff,
                    GrUserStencilOp::kReplace,
                    GrUserStencilOp::kReplace,
                    0xffff>());

    GrPaint paint;
    DrawPathArgs drawArgs{args.fContext,
                          std::move(paint),
                          &kIncrementStencil,
                          args.fSurfaceDrawContext,
                          nullptr,
                          args.fClipConservativeBounds,
                          args.fViewMatrix,
                          args.fShape,
                          (GrAA::kYes == args.fDoStencilMSAA) ? GrAAType::kMSAA : GrAAType::kNone,
                          false};
    this->drawPath(drawArgs);
}

// ============================================================================
// 2. PathRendererChain.cpp
// ============================================================================

PathRendererChain::PathRendererChain(GrRecordingContext* context, const Options& options) {
    const GrCaps& caps = *context->priv().caps();
    const bool optimizeSize =
#if defined(SK_ENABLE_OPTIMIZE_SIZE)
            true;
#else
            false;
#endif
    const bool atlasSupported =
            SkToBool(options.fGpuPathRenderers & GpuPathRenderers::kAtlas) &&
            AtlasPathRenderer::IsSupported(context);
    const bool tessSupported =
            SkToBool(options.fGpuPathRenderers & GpuPathRenderers::kTessellation) &&
            TessellationPathRenderer::IsSupported(caps);

    uint32_t kinds[9];
    size_t count = skia_rs_ganesh_ops_path_build_chain_order(
            static_cast<uint32_t>(options.fGpuPathRenderers),
            atlasSupported,
            tessSupported,
            optimizeSize,
            kinds,
            std::size(kinds));

    for (size_t i = 0; i < count; ++i) {
        switch (kinds[i]) {
            case 0:
                fChain.push_back(sk_make_sp<DashLinePathRenderer>());
                break;
            case 1:
                fChain.push_back(sk_make_sp<AAConvexPathRenderer>());
                break;
            case 2:
                fChain.push_back(sk_make_sp<AAHairLinePathRenderer>());
                break;
            case 3:
                fChain.push_back(sk_make_sp<AALinearizingConvexPathRenderer>());
                break;
            case 4:
                if (auto atlasPathRenderer = AtlasPathRenderer::Make(context)) {
                    fAtlasPathRenderer = atlasPathRenderer.get();
                    context->priv().addOnFlushCallbackObject(atlasPathRenderer.get());
                    fChain.push_back(std::move(atlasPathRenderer));
                }
                break;
#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
            case 5:
                fChain.push_back(sk_make_sp<SmallPathRenderer>());
                break;
            case 6:
                fChain.push_back(sk_make_sp<TriangulatingPathRenderer>());
                break;
#endif
            case 7: {
                auto tess = sk_make_sp<TessellationPathRenderer>();
                fTessellationPathRenderer = tess.get();
                fChain.push_back(std::move(tess));
                break;
            }
            case 8:
                fChain.push_back(sk_make_sp<DefaultPathRenderer>());
                break;
            default:
                break;
        }
    }
}

PathRenderer* PathRendererChain::getPathRenderer(const PathRenderer::CanDrawPathArgs& args,
                                                 DrawType drawType,
                                                 PathRenderer::StencilSupport* stencilSupport) {
    FfiChainSelectionState state;
    skia_rs_ganesh_ops_path_chain_select_init(
            static_cast<uint32_t>(drawType), args.fShape->style().isSimpleFill(), &state);
    if (state.rejected_early) {
        return nullptr;
    }

    const auto minStencil = static_cast<PathRenderer::StencilSupport>(state.min_stencil);
    for (int idx = 0; idx < fChain.size(); ++idx) {
        const sk_sp<PathRenderer>& pr = fChain[idx];
        PathRenderer::StencilSupport support = PathRenderer::kNoSupport_StencilSupport;
        if (PathRenderer::kNoSupport_StencilSupport != minStencil) {
            support = pr->getStencilSupport(*args.fShape);
            if (support < minStencil) {
                continue;
            }
        }
        PathRenderer::CanDrawPath canDraw = pr->canDrawPath(args);
        bool done = skia_rs_ganesh_ops_path_chain_select_consider(
                &state, idx, static_cast<uint32_t>(canDraw), static_cast<uint32_t>(support));
        if (done) {
            break;
        }
    }

    if (state.best_index < 0) {
        return nullptr;
    }
    if (stencilSupport) {
        *stencilSupport = static_cast<PathRenderer::StencilSupport>(state.best_stencil_support);
    }
    return fChain[state.best_index].get();
}

}  // namespace skgpu::ganesh

// ============================================================================
// 3. GrDrawOpTest.cpp
// ============================================================================

#if defined(GPU_TEST_UTILS)

const GrUserStencilSettings* GrGetRandomStencil(SkRandom* random, GrContext_Base* context) {
    static constexpr GrUserStencilSettings kReads(
        GrUserStencilSettings::StaticInit<
            0x8080,
            GrUserStencilTest::kLess,
            0xffff,
            GrUserStencilOp::kKeep,
            GrUserStencilOp::kKeep,
            0xffff>());
    static constexpr GrUserStencilSettings kWrites(
        GrUserStencilSettings::StaticInit<
            0xffff,
            GrUserStencilTest::kAlways,
            0xffff,
            GrUserStencilOp::kReplace,
            GrUserStencilOp::kReplace,
            0xffff>());
    static constexpr GrUserStencilSettings kReadsAndWrites(
        GrUserStencilSettings::StaticInit<
            0x8000,
            GrUserStencilTest::kEqual,
            0x6000,
            GrUserStencilOp::kIncWrap,
            GrUserStencilOp::kInvert,
            0x77ff>());

    static const auto kStencilSettings = std::to_array<const GrUserStencilSettings*>({
            &GrUserStencilSettings::kUnused,
            &kReads,
            &kWrites,
            &kReadsAndWrites,
    });
    const bool avoid = context->priv().caps()->avoidStencilBuffers();
    const uint32_t r = avoid ? 0 : random->nextULessThan(std::size(kStencilSettings));
    const uint32_t idx = skia_rs_ganesh_ops_path_select_random_stencil(avoid, r);
    return kStencilSettings[idx];
}

#endif

// ============================================================================
// 4. DashLinePathRenderer.cpp
// ============================================================================

namespace skgpu::ganesh {

PathRenderer::CanDrawPath DashLinePathRenderer::onCanDrawPath(const CanDrawPathArgs& args) const {
    SkPoint pts[2];
    bool inverted = false;
    bool isDashed = args.fShape->style().isDashed();
    bool isLine = isDashed && args.fShape->asLine(pts, &inverted);
    SkASSERT(!isLine || !inverted);
    bool canDash = isLine && DashOp::CanDrawDashLine(pts, args.fShape->style(), *args.fViewMatrix);
    return static_cast<CanDrawPath>(
            skia_rs_ganesh_ops_path_dash_line_can_draw(isDashed, isLine, canDash));
}

bool DashLinePathRenderer::onDrawPath(const DrawPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "DashLinePathRenderer::onDrawPath");
    auto aaMode = static_cast<DashOp::AAMode>(
            skia_rs_ganesh_ops_path_dash_line_aa_mode(static_cast<uint32_t>(args.fAAType)));
    SkPoint pts[2];
    SkAssertResult(args.fShape->asLine(pts, nullptr));
    GrOp::Owner op = DashOp::MakeDashLineOp(args.fContext, std::move(args.fPaint),
                                            *args.fViewMatrix, pts, aaMode, args.fShape->style(),
                                            args.fUserStencilSettings);
    if (!op) {
        return false;
    }
    args.fSurfaceDrawContext->addDrawOp(args.fClip, std::move(op));
    return true;
}

}  // namespace skgpu::ganesh

// ============================================================================
// 5. SoftwarePathRenderer.cpp
// ============================================================================

namespace {

class SoftwarePathData {
public:
    SoftwarePathData(const SkIRect& maskBounds, const SkMatrix& viewMatrix,
                     const GrStyledShape& shape, GrAA aa)
            : fMaskBounds(maskBounds)
            , fViewMatrix(viewMatrix)
            , fShape(shape)
            , fAA(aa) {}

    const SkIRect& getMaskBounds() const { return fMaskBounds; }
    const SkMatrix* getViewMatrix() const { return &fViewMatrix; }
    const GrStyledShape& getShape() const { return fShape; }
    GrAA getAA() const { return fAA; }

private:
    SkIRect fMaskBounds;
    SkMatrix fViewMatrix;
    GrStyledShape fShape;
    GrAA fAA;
};

GrSurfaceProxyView make_deferred_mask_texture_view(GrRecordingContext* rContext,
                                                   SkBackingFit fit,
                                                   SkISize dimensions) {
    GrProxyProvider* proxyProvider = rContext->priv().proxyProvider();
    const GrCaps* caps = rContext->priv().caps();

    const GrBackendFormat format = caps->getDefaultBackendFormat(GrColorType::kAlpha_8,
                                                                 GrRenderable::kNo);
    skgpu::Swizzle swizzle = caps->getReadSwizzle(format, GrColorType::kAlpha_8);
    auto proxy = proxyProvider->createProxy(format,
                                            dimensions,
                                            GrRenderable::kNo,
                                            1,
                                            skgpu::Mipmapped::kNo,
                                            fit,
                                            skgpu::Budgeted::kYes,
                                            GrProtected::kNo,
                                            /*label=*/"MakeDeferredMaskTextureView");
    return {std::move(proxy), kTopLeft_GrSurfaceOrigin, swizzle};
}

}  // namespace

namespace skgpu::ganesh {

PathRenderer::CanDrawPath SoftwarePathRenderer::onCanDrawPath(const CanDrawPathArgs& args) const {
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_software_can_draw(
            args.fShape->style().applies(),
            SkToBool(fProxyProvider),
            static_cast<uint32_t>(args.fAAType)));
}

bool SoftwarePathRenderer::GetShapeAndClipBounds(SurfaceDrawContext* sdc,
                                                 const GrClip* clip,
                                                 const GrStyledShape& shape,
                                                 const SkMatrix& matrix,
                                                 SkIRect* unclippedDevShapeBounds,
                                                 SkIRect* clippedDevShapeBounds,
                                                 SkIRect* devClipBounds) {
    *devClipBounds = clip ? clip->getConservativeBounds()
                          : SkIRect::MakeWH(sdc->width(), sdc->height());
    SkRect shapeBounds = shape.styledBounds();
    float m9[9];
    matrix.get9(m9);
    return skia_rs_ganesh_ops_path_software_shape_and_clip_bounds(
            &shapeBounds, m9, devClipBounds, unclippedDevShapeBounds, clippedDevShapeBounds);
}

void SoftwarePathRenderer::DrawNonAARect(SurfaceDrawContext* sdc,
                                         GrPaint&& paint,
                                         const GrUserStencilSettings& userStencilSettings,
                                         const GrClip* clip,
                                         const SkMatrix& viewMatrix,
                                         const SkRect& rect,
                                         const SkMatrix& localMatrix) {
    sdc->stencilRect(clip, &userStencilSettings, std::move(paint), GrAA::kNo,
                     viewMatrix, rect, &localMatrix);
}

void SoftwarePathRenderer::DrawAroundInvPath(SurfaceDrawContext* sdc,
                                             GrPaint&& paint,
                                             const GrUserStencilSettings& userStencilSettings,
                                             const GrClip* clip,
                                             const SkMatrix& viewMatrix,
                                             const SkIRect& devClipBounds,
                                             const SkIRect& devPathBounds) {
    SkMatrix invert;
    if (!viewMatrix.invert(&invert)) {
        return;
    }
    SkRect rects[4];
    size_t count = skia_rs_ganesh_ops_path_software_inv_outer_rects(
            &devClipBounds, &devPathBounds, rects);
    for (size_t i = 0; i < count; ++i) {
        if (i + 1 == count) {
            DrawNonAARect(sdc, std::move(paint), userStencilSettings, clip,
                          SkMatrix::I(), rects[i], invert);
        } else {
            DrawNonAARect(sdc, GrPaint::Clone(paint), userStencilSettings, clip,
                          SkMatrix::I(), rects[i], invert);
        }
    }
}

void SoftwarePathRenderer::DrawToTargetWithShapeMask(
        GrSurfaceProxyView view,
        SurfaceDrawContext* sdc,
        GrPaint&& paint,
        const GrUserStencilSettings& userStencilSettings,
        const GrClip* clip,
        const SkMatrix& viewMatrix,
        const SkIRect& deviceSpaceRectToDraw) {
    float vm9[9], inv9[9], mask9[9];
    viewMatrix.get9(vm9);
    SkRect dstRect, maskSubset;
    if (!skia_rs_ganesh_ops_path_software_mask_draw_plan(
                vm9, &deviceSpaceRectToDraw, inv9, &dstRect, mask9, &maskSubset)) {
        return;
    }
    SkMatrix invert, maskMatrix;
    invert.set9(inv9);
    maskMatrix.set9(mask9);

    view.concatSwizzle(skgpu::Swizzle("aaaa"));
    paint.setCoverageFragmentProcessor(GrTextureEffect::MakeSubset(std::move(view),
                                                                   kPremul_SkAlphaType,
                                                                   maskMatrix,
                                                                   GrSamplerState::Filter::kNearest,
                                                                   maskSubset,
                                                                   *sdc->caps()));
    DrawNonAARect(sdc, std::move(paint), userStencilSettings, clip, SkMatrix::I(),
                  dstRect, invert);
}

bool SoftwarePathRenderer::onDrawPath(const DrawPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "SoftwarePathRenderer::onDrawPath");
    if (!fProxyProvider) {
        return false;
    }
    SkASSERT(!args.fShape->style().applies());
    bool inverseFilled = args.fShape->inverseFilled() &&
                         !GrIsStrokeHairlineOrEquivalent(args.fShape->style(),
                                                         *args.fViewMatrix, nullptr);

    SkIRect unclippedDevShapeBounds, clippedDevShapeBounds, devClipBounds;
    if (!GetShapeAndClipBounds(args.fSurfaceDrawContext,
                               args.fClip, *args.fShape,
                               *args.fViewMatrix, &unclippedDevShapeBounds,
                               &clippedDevShapeBounds,
                               &devClipBounds)) {
        if (inverseFilled) {
            DrawAroundInvPath(args.fSurfaceDrawContext, std::move(args.fPaint),
                              *args.fUserStencilSettings, args.fClip, *args.fViewMatrix,
                              devClipBounds, unclippedDevShapeBounds);
        }
        return true;
    }

    SkIRect boundsForMask;
    bool useCache = skia_rs_ganesh_ops_path_software_decide_cache(
            fAllowCaching,
            inverseFilled,
            args.fViewMatrix->preservesAxisAlignment(),
            args.fShape->hasUnstyledKey(),
            static_cast<uint32_t>(args.fAAType),
            &unclippedDevShapeBounds,
            &clippedDevShapeBounds,
            args.fSurfaceDrawContext->caps()->maxTextureSize(),
            &boundsForMask);

    skgpu::UniqueKey maskKey;
    if (useCache) {
        static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
        skgpu::UniqueKey::Builder builder(&maskKey, kDomain, 7 + args.fShape->unstyledKeySize(),
                                          "SW Path Mask");
        float vm9[9];
        args.fViewMatrix->get9(vm9);
        const bool androidFramework =
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
                true;
#else
                false;
#endif
        uint32_t hdr[7];
        skia_rs_ganesh_ops_path_software_mask_key_header(
                &boundsForMask,
                vm9,
                args.fShape->style().isSimpleHairline(),
                static_cast<uint32_t>(args.fShape->style().strokeRec().getCap()),
                androidFramework,
                hdr);
        for (int i = 0; i < 7; ++i) {
            builder[i] = hdr[i];
        }
        args.fShape->writeUnstyledKey(&builder[7]);
    }

    GrSurfaceProxyView view;
    if (useCache) {
        sk_sp<GrTextureProxy> proxy = fProxyProvider->findOrCreateProxyByUniqueKey(maskKey);
        if (proxy) {
            skgpu::Swizzle swizzle = args.fSurfaceDrawContext->caps()->getReadSwizzle(
                    proxy->backendFormat(), GrColorType::kAlpha_8);
            view = {std::move(proxy), kTopLeft_GrSurfaceOrigin, swizzle};
            args.fContext->priv().stats()->incNumPathMasksCacheHits();
        }
    }
    if (!view) {
        SkBackingFit fit = useCache ? SkBackingFit::kExact : SkBackingFit::kApprox;
        GrAA aa = GrAA(GrAAType::kCoverage == args.fAAType);

        SkTaskGroup* taskGroup = nullptr;
        if (auto direct = args.fContext->asDirectContext()) {
            taskGroup = direct->priv().getTaskGroup();
        }

        if (taskGroup) {
            view = make_deferred_mask_texture_view(args.fContext, fit, boundsForMask.size());
            if (!view) {
                return false;
            }
            auto uploader = std::make_unique<GrTDeferredProxyUploader<SoftwarePathData>>(
                    boundsForMask, *args.fViewMatrix, *args.fShape, aa);
            GrTDeferredProxyUploader<SoftwarePathData>* uploaderRaw = uploader.get();

            auto drawAndUploadMask = [uploaderRaw] {
                TRACE_EVENT0("skia.gpu", "Threaded SW Mask Render");
                GrSWMaskHelper helper(uploaderRaw->getPixels());
                if (helper.init(uploaderRaw->data().getMaskBounds())) {
                    helper.drawShape(uploaderRaw->data().getShape(),
                                     *uploaderRaw->data().getViewMatrix(),
                                     uploaderRaw->data().getAA(), 0xFF);
                } else {
                    SkDEBUGFAIL("Unable to allocate SW mask.");
                }
                uploaderRaw->signalAndFreeData();
            };
            taskGroup->add(std::move(drawAndUploadMask));
            view.asTextureProxy()->texPriv().setDeferredUploader(std::move(uploader));
        } else {
            GrSWMaskHelper helper;
            if (!helper.init(boundsForMask)) {
                return false;
            }
            helper.drawShape(*args.fShape, *args.fViewMatrix, aa, 0xFF);
            view = helper.toTextureView(args.fContext, fit);
        }

        if (!view) {
            return false;
        }
        if (useCache) {
            SkASSERT(view.origin() == kTopLeft_GrSurfaceOrigin);
            auto listener = GrMakeUniqueKeyInvalidationListener(&maskKey,
                                                                args.fContext->priv().contextID());
            fProxyProvider->assignUniqueKeyToProxy(maskKey, view.asTextureProxy());
            args.fShape->addGenIDChangeListener(std::move(listener));
        }
        args.fContext->priv().stats()->incNumPathMasksGenerated();
    }
    SkASSERT(view);
    if (inverseFilled) {
        DrawAroundInvPath(args.fSurfaceDrawContext, GrPaint::Clone(args.fPaint),
                          *args.fUserStencilSettings, args.fClip, *args.fViewMatrix, devClipBounds,
                          unclippedDevShapeBounds);
    }
    DrawToTargetWithShapeMask(std::move(view), args.fSurfaceDrawContext, std::move(args.fPaint),
                              *args.fUserStencilSettings, args.fClip, *args.fViewMatrix,
                              boundsForMask);
    return true;
}

}  // namespace skgpu::ganesh

// ============================================================================
// 6. TriangulatingPathRenderer.cpp
// ============================================================================

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)

#ifndef GR_AA_TESSELLATOR_MAX_VERB_COUNT
#define GR_AA_TESSELLATOR_MAX_VERB_COUNT 10
#endif

namespace {

static sk_sp<SkData> create_tess_data(int numVertices, bool isLinear, SkScalar tol) {
    FfiTessInfo info{numVertices, isLinear, tol};
    return SkData::MakeWithCopy(&info, sizeof(info));
}

bool tess_cache_match(const SkData* data, SkScalar tol) {
    SkASSERT(data);
    return skia_rs_ganesh_ops_path_triangulating_cache_match(
            static_cast<const FfiTessInfo*>(data->data()), tol);
}

bool tess_is_newer_better(SkData* incumbent, SkData* challenger) {
    return skia_rs_ganesh_ops_path_triangulating_is_newer_better(
            static_cast<const FfiTessInfo*>(incumbent->data()),
            static_cast<const FfiTessInfo*>(challenger->data()));
}

class UniqueKeyInvalidator : public SkIDChangeListener {
public:
    UniqueKeyInvalidator(const skgpu::UniqueKey& key, uint32_t contextUniqueID)
            : fMsg(key, contextUniqueID, /* inThreadSafeCache */ true) {}

private:
    skgpu::UniqueKeyInvalidatedMessage fMsg;

    void changed() override {
        SkMessageBus<skgpu::UniqueKeyInvalidatedMessage, uint32_t>::Post(fMsg);
    }
};

class StaticVertexAllocator : public GrEagerVertexAllocator {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    StaticVertexAllocator(GrResourceProvider* resourceProvider, bool canMapVB)
            : fResourceProvider(resourceProvider), fCanMapVB(canMapVB) {}

#ifdef SK_DEBUG
    ~StaticVertexAllocator() override {
        SkASSERT(!fLockStride && !fVertices && !fVertexBuffer && !fVertexData);
    }
#endif

    void* lock(size_t stride, int eagerCount) override {
        SkASSERT(!fLockStride && !fVertices && !fVertexBuffer && !fVertexData);
        SkASSERT(stride && eagerCount);
        size_t size = SkSafeMath::Mul(eagerCount, stride);
        fVertexBuffer = fResourceProvider->createBuffer(size,
                                                        GrGpuBufferType::kVertex,
                                                        kStatic_GrAccessPattern,
                                                        GrResourceProvider::ZeroInit::kNo);
        if (!fVertexBuffer) {
            return nullptr;
        }
        if (fCanMapVB) {
            fVertices = fVertexBuffer->map();
        }
        if (!fVertices) {
            fVertices = sk_malloc_throw(size);
            fCanMapVB = false;
        }
        fLockStride = stride;
        return fVertices;
    }

    void unlock(int actualCount) override {
        SkASSERT(fLockStride && fVertices && fVertexBuffer && !fVertexData);
        if (fCanMapVB) {
            fVertexBuffer->unmap();
        } else {
            if (fVertexBuffer->updateData(fVertices, 0, actualCount * fLockStride, false)) {
                sk_free(fVertices);
            } else {
                fVertexBuffer.reset();
                fVertices = sk_realloc_throw(fVertices, actualCount * fLockStride);
                fVertexData =
                        GrThreadSafeCache::MakeVertexData(fVertices, actualCount, fLockStride);
                fVertices = nullptr;
                fLockStride = 0;
                return;
            }
        }
        fVertexData = GrThreadSafeCache::MakeVertexData(std::move(fVertexBuffer),
                                                        actualCount, fLockStride);
        fVertices = nullptr;
        fLockStride = 0;
    }

    sk_sp<GrThreadSafeCache::VertexData> detachVertexData() {
        SkASSERT(!fLockStride && !fVertices && !fVertexBuffer);
        return std::move(fVertexData);
    }

private:
    sk_sp<GrThreadSafeCache::VertexData> fVertexData;
    sk_sp<GrGpuBuffer> fVertexBuffer;
    GrResourceProvider* fResourceProvider;
    bool fCanMapVB;
    void* fVertices = nullptr;
    size_t fLockStride = 0;
};

class TriangulatingPathOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelperWithStencil;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const GrStyledShape& shape,
                            const SkMatrix& viewMatrix,
                            SkIRect devClipBounds,
                            GrAAType aaType,
                            const GrUserStencilSettings* stencilSettings) {
        return Helper::FactoryHelper<TriangulatingPathOp>(context, std::move(paint), shape,
                                                          viewMatrix, devClipBounds, aaType,
                                                          stencilSettings);
    }

    const char* name() const override { return "TriangulatingPathOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    TriangulatingPathOp(GrProcessorSet* processorSet,
                        const SkPMColor4f& color,
                        const GrStyledShape& shape,
                        const SkMatrix& viewMatrix,
                        const SkIRect& devClipBounds,
                        GrAAType aaType,
                        const GrUserStencilSettings* stencilSettings)
            : INHERITED(ClassID())
            , fHelper(processorSet, aaType, stencilSettings)
            , fColor(color)
            , fShape(shape)
            , fViewMatrix(viewMatrix)
            , fDevClipBounds(devClipBounds)
            , fAntiAlias(GrAAType::kCoverage == aaType) {
        float vm9[9];
        viewMatrix.get9(vm9);
        SkRect shapeBounds = shape.bounds();
        SkRect devBounds;
        skia_rs_ganesh_ops_path_triangulating_op_bounds(
                &shapeBounds, vm9, shape.inverseFilled(), &fDevClipBounds, &devBounds);
        this->setBounds(devBounds, HasAABloat(fAntiAlias), IsHairline::kNo);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        GrProcessorAnalysisCoverage coverage = fAntiAlias
                                                       ? GrProcessorAnalysisCoverage::kSingleChannel
                                                       : GrProcessorAnalysisCoverage::kNone;
        return fHelper.finalizeProcessors(caps, clip, clampType, coverage, &fColor, nullptr);
    }

private:
    SkPath getPath() const {
        SkASSERT(!fShape.style().applies());
        return fShape.asPath();
    }

    static void CreateKey(skgpu::UniqueKey* key,
                          const GrStyledShape& shape,
                          const SkIRect& devClipBounds) {
        static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
        static constexpr int kClipBoundsCnt = sizeof(devClipBounds) / sizeof(uint32_t);
        uint16_t shapeKeyDataCnt = shape.unstyledKeySize();
        skgpu::UniqueKey::Builder builder(key, kDomain, shapeKeyDataCnt + kClipBoundsCnt, "Path");
        shape.writeUnstyledKey(&builder[0]);
        uint32_t clipWords[4];
        skia_rs_ganesh_ops_path_triangulating_key_clip_words(
                shape.inverseFilled(), &devClipBounds, clipWords);
        memcpy(&builder[shapeKeyDataCnt], clipWords, sizeof(clipWords));
        builder.finish();
    }

    [[nodiscard]] static bool Triangulate(GrEagerVertexAllocator* allocator,
                                          const SkMatrix& viewMatrix,
                                          const GrStyledShape& shape,
                                          const SkIRect& devClipBounds,
                                          SkScalar tol,
                                          bool* isLinear,
                                          int* vertexCount) {
        float vm9[9];
        viewMatrix.get9(vm9);
        SkRect clipBounds;
        if (!skia_rs_ganesh_ops_path_triangulating_local_clip(vm9, &devClipBounds, &clipBounds)) {
            *isLinear = true;
            *vertexCount = 0;
            return true;
        }
        SkASSERT(!shape.style().applies());
        SkPath path = shape.asPath();
        return GrTriangulator::PathToTriangles(path, tol, clipBounds, allocator, isLinear,
                                               vertexCount);
    }

    [[nodiscard]] bool createNonAAMesh(GrMeshDrawTarget* target) {
        SkASSERT(!fAntiAlias);
        GrResourceProvider* rp = target->resourceProvider();
        auto threadSafeCache = target->threadSafeCache();

        skgpu::UniqueKey key;
        CreateKey(&key, fShape, fDevClipBounds);

        SkScalar tol = GrPathUtils::scaleToleranceToSrc(GrPathUtils::kDefaultTolerance,
                                                        fViewMatrix, fShape.bounds());

        if (!fVertexData) {
            auto [cachedVerts, data] = threadSafeCache->findVertsWithData(key);
            if (cachedVerts && tess_cache_match(data.get(), tol)) {
                fVertexData = std::move(cachedVerts);
            }
        }

        if (fVertexData) {
            if (!fVertexData->gpuBuffer()) {
                sk_sp<GrGpuBuffer> buffer = rp->createBuffer(fVertexData->vertices(),
                                                             fVertexData->size(),
                                                             GrGpuBufferType::kVertex,
                                                             kStatic_GrAccessPattern);
                if (!buffer) {
                    return false;
                }
                fVertexData->setGpuBuffer(std::move(buffer));
            }
            fMesh = CreateMesh(target, fVertexData->refGpuBuffer(), 0, fVertexData->numVertices());
            return true;
        }

        bool canMapVB = GrCaps::kNone_MapFlags != target->caps().mapBufferFlags();
        StaticVertexAllocator allocator(rp, canMapVB);

        bool isLinear;
        int vertexCount;
        if (!Triangulate(&allocator, fViewMatrix, fShape, fDevClipBounds, tol,
                         &isLinear, &vertexCount)) {
            return false;
        }

        fVertexData = allocator.detachVertexData();
        if (vertexCount == 0) {
            return true;
        }

        key.setCustomData(create_tess_data(vertexCount, isLinear, tol));
        auto [tmpV, tmpD] = threadSafeCache->addVertsWithData(key, fVertexData,
                                                              tess_is_newer_better);
        if (tmpV != fVertexData) {
            SkASSERT(!tmpV->gpuBuffer());
        } else {
            fShape.addGenIDChangeListener(
                    sk_make_sp<UniqueKeyInvalidator>(key, target->contextUniqueID()));
        }

        if (fVertexData->gpuBuffer()) {
            fMesh = CreateMesh(target, fVertexData->refGpuBuffer(), 0, fVertexData->numVertices());
            return true;
        }
        return false;
    }

    [[nodiscard]] bool createAAMesh(GrMeshDrawTarget* target) {
        SkASSERT(!fVertexData);
        SkASSERT(fAntiAlias);
        SkPath path = this->getPath().makeTransform(fViewMatrix);
        if (path.isEmpty()) {
            return true;
        }
        SkRect clipBounds = SkRect::Make(fDevClipBounds);
        SkScalar tol = GrPathUtils::kDefaultTolerance;
        sk_sp<const GrBuffer> vertexBuffer;
        int firstVertex;
        GrEagerDynamicVertexAllocator allocator(target, &vertexBuffer, &firstVertex);
        int vertexCount;
        if (!GrAATriangulator::PathToAATriangles(path, tol, clipBounds, &allocator, &vertexCount)) {
            return false;
        }
        if (vertexCount == 0) {
            return true;
        }
        fMesh = CreateMesh(target, std::move(vertexBuffer), firstVertex, vertexCount);
        return true;
    }

    GrProgramInfo* programInfo() override { return fProgramInfo; }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        GrGeometryProcessor* gp;
        {
            using namespace GrDefaultGeoProcFactory;
            Color color(fColor);
            LocalCoords::Type localCoordsType = fHelper.usesLocalCoords()
                                                        ? LocalCoords::kUsePosition_Type
                                                        : LocalCoords::kUnused_Type;
            Coverage::Type coverageType;
            if (fAntiAlias) {
                coverageType = fHelper.compatibleWithCoverageAsAlpha()
                                       ? Coverage::kAttributeTweakAlpha_Type
                                       : Coverage::kAttribute_Type;
            } else {
                coverageType = Coverage::kSolid_Type;
            }
            if (fAntiAlias) {
                gp = GrDefaultGeoProcFactory::MakeForDeviceSpace(arena, color, coverageType,
                                                                 localCoordsType, fViewMatrix);
            } else {
                gp = GrDefaultGeoProcFactory::Make(arena, color, coverageType, localCoordsType,
                                                   fViewMatrix);
            }
        }
        if (!gp) {
            return;
        }
        GrPrimitiveType primitiveType = TRIANGULATOR_WIREFRAME ? GrPrimitiveType::kLines
                                                               : GrPrimitiveType::kTriangles;
        fProgramInfo = fHelper.createProgramInfoWithStencil(caps, arena, writeView,
                                                            usesMSAASurface,
                                                            std::move(appliedClip), dstProxyView,
                                                            gp, primitiveType,
                                                            renderPassXferBarriers, colorLoadOp);
    }

    void onPrePrepareDraws(GrRecordingContext* rContext,
                           const GrSurfaceProxyView& writeView,
                           GrAppliedClip* clip,
                           const GrDstProxyView& dstProxyView,
                           GrXferBarrierFlags renderPassXferBarriers,
                           GrLoadOp colorLoadOp) override {
        TRACE_EVENT0("skia.gpu", TRACE_FUNC);
        INHERITED::onPrePrepareDraws(rContext, writeView, clip, dstProxyView,
                                     renderPassXferBarriers, colorLoadOp);
        if (fAntiAlias) {
            return;
        }

        auto threadSafeViewCache = rContext->priv().threadSafeCache();
        skgpu::UniqueKey key;
        CreateKey(&key, fShape, fDevClipBounds);
        SkScalar tol = GrPathUtils::scaleToleranceToSrc(GrPathUtils::kDefaultTolerance,
                                                        fViewMatrix, fShape.bounds());

        auto [cachedVerts, data] = threadSafeViewCache->findVertsWithData(key);
        if (cachedVerts && tess_cache_match(data.get(), tol)) {
            fVertexData = std::move(cachedVerts);
            return;
        }

        GrCpuVertexAllocator allocator;
        bool isLinear;
        int vertexCount;
        if (!Triangulate(&allocator, fViewMatrix, fShape, fDevClipBounds, tol,
                         &isLinear, &vertexCount) ||
            vertexCount == 0) {
            return;
        }

        fVertexData = allocator.detachVertexData();
        key.setCustomData(create_tess_data(vertexCount, isLinear, tol));
        auto [tmpV, tmpD] = threadSafeViewCache->addVertsWithData(key, fVertexData,
                                                                  tess_is_newer_better);
        if (tmpV != fVertexData) {
            SkASSERT(tess_cache_match(tmpD.get(), tol));
            fVertexData = std::move(tmpV);
        } else {
            fShape.addGenIDChangeListener(
                    sk_make_sp<UniqueKeyInvalidator>(key, rContext->priv().contextID()));
        }
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        return fAntiAlias ? this->createAAMesh(target) : this->createNonAAMesh(target);
    }

    static GrSimpleMesh* CreateMesh(GrMeshDrawTarget* target,
                                    sk_sp<const GrBuffer> vb,
                                    int firstVertex,
                                    int count) {
        auto mesh = target->allocMesh();
        mesh->set(std::move(vb), count, firstVertex);
        return mesh;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (!fMesh) {
            return true;
        }
        if (!fProgramInfo) {
            this->createProgramInfo(flushState);
            if (!fProgramInfo) {
                return false;
            }
        }
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        return flushState->drawMesh(*fMesh);
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        return SkStringPrintf("Color 0x%08x, aa: %d\n%s",
                              fColor.toBytes_RGBA(), fAntiAlias, fHelper.dumpInfo().c_str());
    }
#endif

    Helper fHelper;
    SkPMColor4f fColor;
    GrStyledShape fShape;
    SkMatrix fViewMatrix;
    SkIRect fDevClipBounds;
    bool fAntiAlias;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;
    sk_sp<GrThreadSafeCache::VertexData> fVertexData;

    using INHERITED = GrMeshDrawOp;
};

}  // namespace

#if defined(GPU_TEST_UTILS)

GR_DRAW_OP_TEST_DEFINE(TriangulatingPathOp) {
    SkMatrix viewMatrix = GrTest::TestMatrixInvertible(random);
    const SkPath& path = GrTest::TestPath(random);
    SkIRect devClipBounds = SkIRect::MakeLTRB(
            random->nextU(), random->nextU(), random->nextU(), random->nextU());
    devClipBounds.sort();
    static constexpr auto kAATypes = std::to_array<GrAAType>({
            GrAAType::kNone,
            GrAAType::kMSAA,
            GrAAType::kCoverage,
    });
    GrAAType aaType;
    do {
        aaType = kAATypes[random->nextULessThan(std::size(kAATypes))];
    } while (GrAAType::kMSAA == aaType && numSamples <= 1);
    GrStyle style;
    do {
        GrTest::TestStyle(random, &style);
    } while (!style.isSimpleFill());
    GrStyledShape shape(path, style);
    return TriangulatingPathOp::Make(context, std::move(paint), shape, viewMatrix, devClipBounds,
                                     aaType, GrGetRandomStencil(random, context));
}

#endif

namespace skgpu::ganesh {

TriangulatingPathRenderer::TriangulatingPathRenderer()
        : fMaxVerbCount(GR_AA_TESSELLATOR_MAX_VERB_COUNT) {}

PathRenderer::CanDrawPath TriangulatingPathRenderer::onCanDrawPath(
        const CanDrawPathArgs& args) const {
    const bool isDMSAA = SkToBool(args.fSurfaceProps->flags() & SkSurfaceProps::kDynamicMSAA_Flag);
    const bool isSimpleFill = args.fShape->style().isSimpleFill();
    const bool knownConvex = args.fShape->knownToBeConvex();
    int verbCount = 0;
    if (!isDMSAA && isSimpleFill && !knownConvex) {
        verbCount = args.fShape->asPath().countVerbs();
    }
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_triangulating_can_draw(
            isDMSAA,
            isSimpleFill,
            knownConvex,
            verbCount,
            fMaxVerbCount,
            static_cast<uint32_t>(args.fAAType),
            args.fShape->hasUnstyledKey()));
}

bool TriangulatingPathRenderer::onDrawPath(const DrawPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "GrTriangulatingPathRenderer::onDrawPath");
    GrOp::Owner op = TriangulatingPathOp::Make(
            args.fContext, std::move(args.fPaint), *args.fShape, *args.fViewMatrix,
            *args.fClipConservativeBounds, args.fAAType, args.fUserStencilSettings);
    args.fSurfaceDrawContext->addDrawOp(args.fClip, std::move(op));
    return true;
}

}  // namespace skgpu::ganesh

#endif  // SK_ENABLE_OPTIMIZE_SIZE
