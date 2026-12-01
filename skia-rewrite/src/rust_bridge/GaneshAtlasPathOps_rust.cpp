/*
 * Safe Rust bridge for Phase 4A.10 (`skia-rs-ganesh-ops-path`):
 *   - src/gpu/ganesh/ops/AtlasInstancedHelper.cpp
 *   - src/gpu/ganesh/ops/AtlasPathRenderer.cpp
 *   - src/gpu/ganesh/ops/AtlasRenderTask.cpp
 *   - src/gpu/ganesh/ops/DrawAtlasPathOp.cpp
 */

#include "src/gpu/ganesh/ops/AtlasInstancedHelper.h"
#include "src/gpu/ganesh/ops/AtlasPathRenderer.h"
#include "src/gpu/ganesh/ops/AtlasRenderTask.h"
#include "src/gpu/ganesh/ops/DrawAtlasPathOp.h"

#include "include/core/SkBlendMode.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAlignedStorage.h"
#include "include/private/SkAssert.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkIPoint16.h"
#include "src/core/SkSLTypeShared.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClip.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawingManager.h"
#include "src/gpu/ganesh/GrDstProxyView.h"
#include "src/gpu/ganesh/GrDynamicAtlas.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrGpu.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrNativeRect.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrRenderTask.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrModulateAtlasCoverageEffect.h"
#include "src/gpu/ganesh/geometry/GrQuad.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/ganesh/ops/FillPathFlags.h"
#include "src/gpu/ganesh/ops/FillRectOp.h"
#include "src/gpu/ganesh/ops/GrDrawOp.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/gpu/ganesh/ops/PathStencilCoverOp.h"
#include "src/gpu/ganesh/ops/TessellationPathRenderer.h"

#include <cstdint>
#include <cstring>
#include <initializer_list>
#include <memory>
#include <utility>

using namespace skia_private;

namespace {

struct FfiOwnedString;

struct FfiAtlasInjectedSksl {
    FfiOwnedString* vert_main;
    FfiOwnedString* vert_bounds;
    FfiOwnedString* frag_prefix;
    FfiOwnedString* frag_lookup_coord;
    FfiOwnedString* frag_suffix;
    FfiOwnedString* frag_output;
};

struct FfiAtlasSizeConfig {
    float atlas_max_size;
    float atlas_max_path_width;
    int32_t atlas_initial_size;
};

struct FfiAtlasPathKeyData {
    uint64_t path_gen_id;
    float affine_matrix[6];
    uint32_t fill_rule;
    uint32_t padding;
};

struct FfiAtlasPlacement {
    SkIRect dev_ibounds;
    int32_t width_in_atlas;
    int32_t height_in_atlas;
    bool transposed_in_atlas;
};

struct FfiAtlasClosePlan {
    bool clear_as_draw;
    bool reset_stencil_on_cover;
    SkRect cover_rect;
};

template <typename T>
bool refs_atlas(const T* proxyOwner, const GrSurfaceProxy* atlasProxy) {
    bool refsAtlas = false;
    auto checkForAtlasRef = [atlasProxy, &refsAtlas](GrSurfaceProxy* proxy, skgpu::Mipmapped) {
        if (proxy == atlasProxy) {
            refsAtlas = true;
        }
    };
    if (proxyOwner) {
        proxyOwner->visitProxies(checkForAtlasRef);
    }
    return refsAtlas;
}

#ifdef SK_DEBUG
void validate_atlas_dependencies(
        const TArray<sk_sp<skgpu::ganesh::AtlasRenderTask>>& atlasTasks) {
    for (int i = atlasTasks.size() - 1; i >= 1; --i) {
        auto atlasTask = atlasTasks[i].get();
        auto previousAtlasTask = atlasTasks[i - 1].get();
        for (GrRenderTask* previousAtlasUser : previousAtlasTask->dependents()) {
            SkASSERT(atlasTask->dependsOn(previousAtlasUser));
        }
    }
}
#endif

}  // namespace

extern "C" {

const char* skia_rs_ganesh_ops_path_string_data(const FfiOwnedString* s);
void skia_rs_ganesh_ops_path_string_free(FfiOwnedString* s);

size_t skia_rs_ganesh_ops_path_atlas_pack_instance(
        uint32_t shader_flags, int16_t loc_x, int16_t loc_y,
        const SkIRect* dev_ibounds, bool transposed, float* out_floats6);

void skia_rs_ganesh_ops_path_atlas_adjust_uniform(int32_t width, int32_t height, float* out_xy);

void skia_rs_ganesh_ops_path_atlas_injected_sksl(
        uint32_t shader_flags, const char* dev_coord_var,
        const char* atlas_coord_vs_out, const char* atlas_coord_fs_in,
        const char* atlas_bounds_vs_out, const char* atlas_bounds_fs_in,
        const char* atlas_adjust_name, const char* output_coverage,
        FfiAtlasInjectedSksl* out);

FfiOwnedString* skia_rs_ganesh_ops_path_draw_atlas_vertex_sksl(
        bool vertex_id_support, bool uses_local_coords);

void skia_rs_ganesh_ops_path_atlas_size_config(
        float max_texture_atlas_size, int32_t max_preferred_rt_size,
        FfiAtlasSizeConfig* out_cfg);

bool skia_rs_ganesh_ops_path_atlas_is_supported(
        bool is_direct_context, int32_t internal_msaa_count, bool tessellation_supported);

bool skia_rs_ganesh_ops_path_atlas_fits(
        const SkRect* path_dev_bounds, uint32_t fallback_aa_type, float atlas_max_path_width);

bool skia_rs_ganesh_ops_path_atlas_is_visible(
        const SkRect* path_dev_bounds, const SkIRect* clip_bounds);

void skia_rs_ganesh_ops_path_atlas_build_key(
        const float* m9, uint32_t path_gen_id, uint32_t fill_rule, FfiAtlasPathKeyData* out_key);

void skia_rs_ganesh_ops_path_atlas_placement(
        const SkRect* path_dev_bounds, FfiAtlasPlacement* out_placement);

uint32_t skia_rs_ganesh_ops_path_atlas_can_draw(
        bool is_simple_fill, uint32_t aa_type, int32_t proxy_num_samples,
        bool known_to_be_convex, bool has_path_effect, bool has_perspective,
        const SkRect* path_dev_bounds, float atlas_max_path_width);

void skia_rs_ganesh_ops_path_atlas_clip_params(
        int16_t loc_x, int16_t loc_y, const SkIRect* dev_ibounds, const SkIRect* draw_bounds,
        bool transposed, bool is_inverse_fill, float* out_atlas_m9, uint32_t* out_flags);

void skia_rs_ganesh_ops_path_atlas_path_to_atlas_matrix(
        const float* view_m9, SkIPoint path_dev_top_left, int16_t loc_x, int16_t loc_y,
        bool transposed, float* out_m9);

void skia_rs_ganesh_ops_path_atlas_close_plan(
        const SkRect* draw_rect, bool perform_color_clears_as_draws,
        bool perform_stencil_clears_as_draws, bool discard_stencil_values,
        FfiAtlasClosePlan* out_plan);

}  // extern "C"

// ============================================================================
// 1. AtlasInstancedHelper.cpp
// ============================================================================

namespace skgpu::ganesh {

void AtlasInstancedHelper::getKeyBits(KeyBuilder* b) const {
    b->addBits(kNumShaderFlags, static_cast<int>(fShaderFlags), "atlasFlags");
}

void AtlasInstancedHelper::appendInstanceAttribs(
        TArray<GrGeometryProcessor::Attribute>* instanceAttribs) const {
    instanceAttribs->emplace_back("locations", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
    if (fShaderFlags & ShaderFlags::kCheckBounds) {
        instanceAttribs->emplace_back("sizeInAtlas", kFloat2_GrVertexAttribType, SkSLType::kFloat2);
    }
}

void AtlasInstancedHelper::writeInstanceData(VertexWriter* instanceWriter,
                                             const Instance* i) const {
    SkASSERT(i->fLocationInAtlas.x() >= 0);
    SkASSERT(i->fLocationInAtlas.y() >= 0);
    float data[6];
    size_t count = skia_rs_ganesh_ops_path_atlas_pack_instance(
            static_cast<uint32_t>(fShaderFlags),
            i->fLocationInAtlas.x(),
            i->fLocationInAtlas.y(),
            &i->fPathDevIBounds,
            i->fTransposedInAtlas,
            data);
    *instanceWriter << data[0] << data[1] << data[2] << data[3];
    if (count == 6) {
        *instanceWriter << data[4] << data[5];
    }
}

void AtlasInstancedHelper::injectShaderCode(
        const GrGeometryProcessor::ProgramImpl::EmitArgs& args,
        const GrShaderVar& devCoord,
        GrGLSLUniformHandler::UniformHandle* atlasAdjustUniformHandle) const {
    GrGLSLVarying atlasCoord(SkSLType::kFloat2);
    args.fVaryingHandler->addVarying("atlasCoord", &atlasCoord);

    const char* atlasAdjustName;
    *atlasAdjustUniformHandle = args.fUniformHandler->addUniform(
            nullptr, kVertex_GrShaderFlag, SkSLType::kFloat2, "atlas_adjust", &atlasAdjustName);

    GrGLSLVarying atlasBounds(SkSLType::kFloat4);
    const char* boundsVsOut = "";
    const char* boundsFsIn = "";
    if (fShaderFlags & ShaderFlags::kCheckBounds) {
        args.fVaryingHandler->addVarying("atlasbounds", &atlasBounds,
                                         GrGLSLVaryingHandler::Interpolation::kCanBeFlat);
        boundsVsOut = atlasBounds.vsOut();
        boundsFsIn = atlasBounds.fsIn();
    }

    FfiAtlasInjectedSksl sksl{};
    skia_rs_ganesh_ops_path_atlas_injected_sksl(
            static_cast<uint32_t>(fShaderFlags),
            devCoord.c_str(),
            atlasCoord.vsOut(),
            atlasCoord.fsIn(),
            boundsVsOut,
            boundsFsIn,
            atlasAdjustName,
            args.fOutputCoverage,
            &sksl);

    args.fVertBuilder->codeAppend(skia_rs_ganesh_ops_path_string_data(sksl.vert_main));
    if (fShaderFlags & ShaderFlags::kCheckBounds) {
        args.fVertBuilder->codeAppend(skia_rs_ganesh_ops_path_string_data(sksl.vert_bounds));
    }
    args.fFragBuilder->codeAppend(skia_rs_ganesh_ops_path_string_data(sksl.frag_prefix));
    args.fFragBuilder->appendTextureLookup(
            args.fTexSamplers[0], skia_rs_ganesh_ops_path_string_data(sksl.frag_lookup_coord));
    args.fFragBuilder->codeAppend(skia_rs_ganesh_ops_path_string_data(sksl.frag_suffix));
    args.fFragBuilder->codeAppend(skia_rs_ganesh_ops_path_string_data(sksl.frag_output));

    skia_rs_ganesh_ops_path_string_free(sksl.vert_main);
    skia_rs_ganesh_ops_path_string_free(sksl.vert_bounds);
    skia_rs_ganesh_ops_path_string_free(sksl.frag_prefix);
    skia_rs_ganesh_ops_path_string_free(sksl.frag_lookup_coord);
    skia_rs_ganesh_ops_path_string_free(sksl.frag_suffix);
    skia_rs_ganesh_ops_path_string_free(sksl.frag_output);
}

void AtlasInstancedHelper::setUniformData(
        const GrGLSLProgramDataManager& pdman,
        const GrGLSLUniformHandler::UniformHandle& atlasAdjustUniformHandle) const {
    SkASSERT(fAtlasProxy->isInstantiated());
    SkISize dimensions = fAtlasProxy->backingStoreDimensions();
    float xy[2];
    skia_rs_ganesh_ops_path_atlas_adjust_uniform(dimensions.width(), dimensions.height(), xy);
    pdman.set2f(atlasAdjustUniformHandle, xy[0], xy[1]);
}

// ============================================================================
// 2. AtlasPathRenderer.cpp
// ============================================================================

constexpr static auto kAtlasAlpha8Type = GrColorType::kAlpha_8;
constexpr static auto kAtlasAlgorithm = GrDynamicAtlas::RectanizerAlgorithm::kPow2;

bool AtlasPathRenderer::IsSupported(GrRecordingContext* rContext) {
#ifdef SK_BUILD_FOR_IOS
    if (rContext->backend() == GrBackendApi::kOpenGL) {
        return false;
    }
#endif
#ifdef SK_BUILD_FOR_WIN
    if (rContext->backend() == GrBackendApi::kDirect3D) {
        return false;
    }
#endif
    const GrCaps& caps = *rContext->priv().caps();
    auto atlasFormat = caps.getDefaultBackendFormat(kAtlasAlpha8Type, GrRenderable::kYes);
    return skia_rs_ganesh_ops_path_atlas_is_supported(
            rContext->asDirectContext() != nullptr,
            caps.internalMultisampleCount(atlasFormat),
            TessellationPathRenderer::IsSupported(caps));
}

sk_sp<AtlasPathRenderer> AtlasPathRenderer::Make(GrRecordingContext* rContext) {
    return IsSupported(rContext)
                   ? sk_sp<AtlasPathRenderer>(new AtlasPathRenderer(rContext->asDirectContext()))
                   : nullptr;
}

AtlasPathRenderer::AtlasPathRenderer(GrDirectContext* dContext) {
    SkASSERT(IsSupported(dContext));
    const GrCaps& caps = *dContext->priv().caps();
    float maxOpt =
#if defined(GPU_TEST_UTILS)
            static_cast<float>(dContext->priv().options().fMaxTextureAtlasSize);
#else
            2048.0f;
#endif
    FfiAtlasSizeConfig cfg{};
    skia_rs_ganesh_ops_path_atlas_size_config(
            maxOpt, caps.maxPreferredRenderTargetSize(), &cfg);
    fAtlasMaxSize = cfg.atlas_max_size;
    fAtlasMaxPathWidth = cfg.atlas_max_path_width;
    fAtlasInitialSize = cfg.atlas_initial_size;
}

bool AtlasPathRenderer::pathFitsInAtlas(const SkRect& pathDevBounds,
                                        GrAAType fallbackAAType) const {
    SkASSERT(fallbackAAType != GrAAType::kNone);
    return skia_rs_ganesh_ops_path_atlas_fits(
            &pathDevBounds, static_cast<uint32_t>(fallbackAAType), fAtlasMaxPathWidth);
}

void AtlasPathRenderer::AtlasPathKey::set(const SkMatrix& m, const SkPath& path) {
    float m9[9];
    m.get9(m9);
    FfiAtlasPathKeyData key{};
    skia_rs_ganesh_ops_path_atlas_build_key(
            m9, path.getGenerationID(), static_cast<uint32_t>(GrFillRuleForSkPath(path)), &key);
    fPathGenID = key.path_gen_id;
    memcpy(fAffineMatrix, key.affine_matrix, sizeof(fAffineMatrix));
    fFillRule = key.fill_rule;
    fPadding = key.padding;
}

bool AtlasPathRenderer::addPathToAtlas(GrRecordingContext* rContext,
                                       const SkMatrix& viewMatrix,
                                       const SkPath& path,
                                       const SkRect& pathDevBounds,
                                       SkIRect* devIBounds,
                                       SkIPoint16* locationInAtlas,
                                       bool* transposedInAtlas,
                                       const DrawRefsAtlasCallback& drawRefsAtlasCallback) {
    SkASSERT(!viewMatrix.hasPerspective());
    FfiAtlasPlacement placement{};
    skia_rs_ganesh_ops_path_atlas_placement(&pathDevBounds, &placement);
    *devIBounds = placement.dev_ibounds;
    *transposedInAtlas = placement.transposed_in_atlas;
    int widthInAtlas = placement.width_in_atlas;
    int heightInAtlas = placement.height_in_atlas;

    AtlasPathKey atlasPathKey;
    if (!path.isVolatile()) {
        atlasPathKey.set(viewMatrix, path);
        if (const SkIPoint16* existingLocation = fAtlasPathCache.find(atlasPathKey)) {
            *locationInAtlas = *existingLocation;
            return true;
        }
    }

    if (fAtlasRenderTasks.empty() ||
        !fAtlasRenderTasks.back()->addPath(viewMatrix, path, devIBounds->topLeft(), widthInAtlas,
                                           heightInAtlas, *transposedInAtlas, locationInAtlas)) {
        auto currentAtlasTask =
                (!fAtlasRenderTasks.empty()) ? fAtlasRenderTasks.back().get() : nullptr;
        if (currentAtlasTask && drawRefsAtlasCallback &&
            drawRefsAtlasCallback(currentAtlasTask->atlasProxy())) {
            return false;
        }
        auto dynamicAtlas = std::make_unique<GrDynamicAtlas>(
                kAtlasAlpha8Type, GrDynamicAtlas::InternalMultisample::kYes,
                SkISize{fAtlasInitialSize, fAtlasInitialSize}, fAtlasMaxSize,
                *rContext->priv().caps(), kAtlasAlgorithm);
        auto newAtlasTask = sk_make_sp<AtlasRenderTask>(rContext,
                                                        sk_make_sp<GrArenas>(),
                                                        std::move(dynamicAtlas));
        rContext->priv().drawingManager()->addAtlasTask(newAtlasTask, currentAtlasTask);
        SkAssertResult(newAtlasTask->addPath(viewMatrix, path, devIBounds->topLeft(), widthInAtlas,
                                             heightInAtlas, *transposedInAtlas, locationInAtlas));
        fAtlasRenderTasks.push_back(std::move(newAtlasTask));
        fAtlasPathCache.reset();
    }

    if (!path.isVolatile()) {
        fAtlasPathCache.set(atlasPathKey, *locationInAtlas);
    }
    return true;
}

PathRenderer::CanDrawPath AtlasPathRenderer::onCanDrawPath(const CanDrawPathArgs& args) const {
#ifdef SK_DEBUG
    if (!fAtlasRenderTasks.empty()) {
        const GrSurfaceProxy* atlasProxy = fAtlasRenderTasks.back()->atlasProxy();
        SkASSERT(!refs_atlas(args.fPaint->getColorFragmentProcessor(), atlasProxy));
        SkASSERT(!refs_atlas(args.fPaint->getCoverageFragmentProcessor(), atlasProxy));
    }
    SkASSERT(!args.fHasUserStencilSettings);
#endif
#ifdef SK_DISABLE_ATLAS_PATH_RENDERER_WITH_COVERAGE_AA
    if (args.fAAType != GrAAType::kMSAA) {
        return CanDrawPath::kNo;
    }
#endif
    SkRect devBounds = args.fViewMatrix->mapRect(args.fShape->bounds());
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_atlas_can_draw(
            args.fShape->style().isSimpleFill(),
            static_cast<uint32_t>(args.fAAType),
            args.fProxy->numSamples(),
            args.fShape->knownToBeConvex(),
            args.fShape->style().hasPathEffect(),
            args.fViewMatrix->hasPerspective(),
            &devBounds,
            fAtlasMaxPathWidth));
}

bool AtlasPathRenderer::onDrawPath(const DrawPathArgs& args) {
    SkPath path = args.fShape->asPath();
    const SkRect pathDevBounds = args.fViewMatrix->mapRect(args.fShape->bounds());
    SkASSERT(this->pathFitsInAtlas(pathDevBounds, args.fAAType));

    SkIRect clipBounds = args.fClip->getConservativeBounds();
    if (!skia_rs_ganesh_ops_path_atlas_is_visible(&pathDevBounds, &clipBounds)) {
        if (path.isInverseFillType()) {
            args.fSurfaceDrawContext->drawPaint(args.fClip, std::move(args.fPaint),
                                                *args.fViewMatrix);
        }
        return true;
    }

    SkIRect devIBounds;
    SkIPoint16 locationInAtlas;
    bool transposedInAtlas;
    SkAssertResult(this->addPathToAtlas(args.fContext, *args.fViewMatrix, path, pathDevBounds,
                                        &devIBounds, &locationInAtlas, &transposedInAtlas,
                                        nullptr));

    const SkIRect& fillBounds = args.fShape->inverseFilled()
            ? (args.fClip
                       ? args.fClip->getConservativeBounds()
                       : args.fSurfaceDrawContext->asSurfaceProxy()->backingStoreBoundsIRect())
            : devIBounds;
    const GrCaps& caps = *args.fSurfaceDrawContext->caps();
    auto op = GrOp::Make<DrawAtlasPathOp>(args.fContext,
                                          args.fSurfaceDrawContext->arenaAlloc(),
                                          fillBounds, *args.fViewMatrix,
                                          std::move(args.fPaint), locationInAtlas,
                                          devIBounds, transposedInAtlas,
                                          fAtlasRenderTasks.back()->readView(caps),
                                          args.fShape->inverseFilled());
    args.fSurfaceDrawContext->addDrawOp(args.fClip, std::move(op));
    return true;
}

GrFPResult AtlasPathRenderer::makeAtlasClipEffect(const SurfaceDrawContext* sdc,
                                                  const GrOp* opBeingClipped,
                                                  std::unique_ptr<GrFragmentProcessor> inputFP,
                                                  const SkIRect& drawBounds,
                                                  const SkMatrix& viewMatrix,
                                                  const SkPath& path) {
    if (viewMatrix.hasPerspective()) {
        return GrFPFailure(std::move(inputFP));
    }
    const SkRect pathDevBounds = viewMatrix.mapRect(path.getBounds());
    if (!skia_rs_ganesh_ops_path_atlas_is_visible(&pathDevBounds, &drawBounds)) {
        return path.isInverseFillType() ? GrFPNullableSuccess(std::move(inputFP))
                                        : GrFPFailure(std::move(inputFP));
    }

    auto fallbackAAType = (sdc->numSamples() > 1 || sdc->canUseDynamicMSAA()) ? GrAAType::kMSAA
                                                                              : GrAAType::kCoverage;
    if (!this->pathFitsInAtlas(pathDevBounds, fallbackAAType)) {
        return GrFPFailure(std::move(inputFP));
    }

    SkIRect devIBounds;
    SkIPoint16 locationInAtlas;
    bool transposedInAtlas;
    auto drawRefsAtlasCallback = [opBeingClipped, &inputFP](const GrSurfaceProxy* atlasProxy) {
        return refs_atlas(opBeingClipped, atlasProxy) || refs_atlas(inputFP.get(), atlasProxy);
    };
    if (!this->addPathToAtlas(sdc->recordingContext(), viewMatrix, path, pathDevBounds, &devIBounds,
                              &locationInAtlas, &transposedInAtlas, drawRefsAtlasCallback)) {
        return GrFPFailure(std::move(inputFP));
    }

    float atlasM9[9];
    uint32_t rawFlags = 0;
    skia_rs_ganesh_ops_path_atlas_clip_params(
            locationInAtlas.x(), locationInAtlas.y(), &devIBounds, &drawBounds,
            transposedInAtlas, path.isInverseFillType(), atlasM9, &rawFlags);
    SkMatrix atlasMatrix;
    atlasMatrix.set9(atlasM9);
    auto flags = static_cast<GrModulateAtlasCoverageEffect::Flags>(rawFlags);
    GrSurfaceProxyView atlasView = fAtlasRenderTasks.back()->readView(*sdc->caps());
    return GrFPSuccess(std::make_unique<GrModulateAtlasCoverageEffect>(flags, std::move(inputFP),
                                                                       std::move(atlasView),
                                                                       atlasMatrix, devIBounds));
}

bool AtlasPathRenderer::preFlush(GrOnFlushResourceProvider* onFlushRP) {
    if (fAtlasRenderTasks.empty()) {
        SkASSERT(fAtlasPathCache.count() == 0);
        return true;
    }
    SkDEBUGCODE(validate_atlas_dependencies(fAtlasRenderTasks);)
    bool successful;
#if defined(GPU_TEST_UTILS)
    if (onFlushRP->failFlushTimeCallbacks()) {
        successful = false;
    } else
#endif
    {
        successful = fAtlasRenderTasks[0]->instantiate(onFlushRP);
        GrTexture* firstAtlas = fAtlasRenderTasks[0]->atlasProxy()->peekTexture();
        SkASSERT(firstAtlas);
        for (int i = 1; successful && i < fAtlasRenderTasks.size(); ++i) {
            auto atlasTask = fAtlasRenderTasks[i].get();
            if (atlasTask->atlasProxy()->backingStoreDimensions() == firstAtlas->dimensions()) {
                successful &= atlasTask->instantiate(onFlushRP, sk_ref_sp(firstAtlas));
            } else {
                SkASSERT(i == fAtlasRenderTasks.size() - 1);
                SkASSERT(atlasTask->atlasProxy()->backingStoreDimensions().area() <
                         firstAtlas->dimensions().area());
                successful &= atlasTask->instantiate(onFlushRP);
            }
        }
    }
    fAtlasRenderTasks.clear();
    fAtlasPathCache.reset();
    return successful;
}

// ============================================================================
// 3. AtlasRenderTask.cpp
// ============================================================================

AtlasRenderTask::AtlasRenderTask(GrRecordingContext* rContext,
                                 sk_sp<GrArenas> arenas,
                                 std::unique_ptr<GrDynamicAtlas> dynamicAtlas)
        : OpsTask(rContext->priv().drawingManager(),
                  dynamicAtlas->writeView(*rContext->priv().caps()),
                  rContext->priv().auditTrail(),
                  std::move(arenas))
        , fDynamicAtlas(std::move(dynamicAtlas)) {}

bool AtlasRenderTask::addPath(const SkMatrix& viewMatrix, const SkPath& path,
                              SkIPoint pathDevTopLeft, int widthInAtlas, int heightInAtlas,
                              bool transposedInAtlas, SkIPoint16* locationInAtlas) {
    SkASSERT(!this->isClosed());
    SkASSERT(this->isEmpty());
    SkASSERT(!fDynamicAtlas->isInstantiated());

    if (GrFillRuleForSkPath(path) == GrFillRule::kNonzero) {
        if (!fWindingPathList.canAdd(path)) return false;
    } else {
        if (!fEvenOddPathList.canAdd(path)) return false;
    }

    if (!fDynamicAtlas->addRect(widthInAtlas, heightInAtlas, locationInAtlas)) {
        return false;
    }

    float vm9[9], outM9[9];
    viewMatrix.get9(vm9);
    skia_rs_ganesh_ops_path_atlas_path_to_atlas_matrix(
            vm9, pathDevTopLeft, locationInAtlas->x(), locationInAtlas->y(),
            transposedInAtlas, outM9);
    SkMatrix pathToAtlasMatrix;
    pathToAtlasMatrix.set9(outM9);

    if (GrFillRuleForSkPath(path) == GrFillRule::kNonzero) {
        fWindingPathList.add(&fPathDrawAllocator, pathToAtlasMatrix, path);
    } else {
        fEvenOddPathList.add(&fPathDrawAllocator, pathToAtlasMatrix, path);
    }
    return true;
}

GrRenderTask::ExpectedOutcome AtlasRenderTask::onMakeClosed(GrRecordingContext* rContext,
                                                            SkIRect* targetUpdateBounds) {
    SkASSERT(this->isEmpty());
    SkASSERT(!fDynamicAtlas->isInstantiated());

    const GrCaps& caps = *rContext->priv().caps();
    this->target(0)->priv().setLazyDimensions(fDynamicAtlas->drawBounds());
    this->target(0)->asRenderTargetProxy()->setNeedsStencil();
    SkRect drawRect = target(0)->getBoundsRect();

    FfiAtlasClosePlan plan{};
    skia_rs_ganesh_ops_path_atlas_close_plan(
            &drawRect,
            caps.performColorClearsAsDraws(),
            caps.performStencilClearsAsDraws(),
            caps.discardStencilValuesAfterRenderPass(),
            &plan);

    if (plan.clear_as_draw) {
        this->setColorLoadOp(GrLoadOp::kDiscard);
        this->setInitialStencilContent(StencilContent::kDontCare);
        constexpr static GrUserStencilSettings kClearStencil(
            GrUserStencilSettings::StaticInit<
                0x0000, GrUserStencilTest::kAlways, 0xffff,
                GrUserStencilOp::kReplace, GrUserStencilOp::kReplace, 0xffff>());
        this->stencilAtlasRect(rContext, drawRect, SK_PMColor4fTRANSPARENT, &kClearStencil);
    } else {
        this->setColorLoadOp(GrLoadOp::kClear);
        this->setInitialStencilContent(StencilContent::kUserBitsCleared);
    }

    for (const auto* pathList : {&fWindingPathList, &fEvenOddPathList}) {
        if (pathList->pathCount() > 0) {
            auto op = GrOp::Make<PathStencilCoverOp>(
                    rContext,
                    pathList->pathDrawList(),
                    pathList->totalCombinedPathVerbCnt(),
                    pathList->pathCount(),
                    GrPaint(),
                    GrAAType::kMSAA,
                    FillPathFlags::kStencilOnly,
                    drawRect);
            this->addAtlasDrawOp(std::move(op), caps);
        }
    }

    const GrUserStencilSettings* stencil;
    if (!plan.reset_stencil_on_cover) {
        constexpr static GrUserStencilSettings kTestStencil(
            GrUserStencilSettings::StaticInit<
                0x0000, GrUserStencilTest::kNotEqual, 0xffff,
                GrUserStencilOp::kKeep, GrUserStencilOp::kKeep, 0xffff>());
        stencil = &kTestStencil;
    } else {
        constexpr static GrUserStencilSettings kTestAndResetStencil(
            GrUserStencilSettings::StaticInit<
                0x0000, GrUserStencilTest::kNotEqual, 0xffff,
                GrUserStencilOp::kZero, GrUserStencilOp::kKeep, 0xffff>());
        stencil = &kTestAndResetStencil;
    }
    this->stencilAtlasRect(rContext, plan.cover_rect, SK_PMColor4fWHITE, stencil);
    this->OpsTask::onMakeClosed(rContext, targetUpdateBounds);
    return ExpectedOutcome::kTargetUnchanged;
}

void AtlasRenderTask::stencilAtlasRect(GrRecordingContext* rContext, const SkRect& rect,
                                       const SkPMColor4f& color,
                                       const GrUserStencilSettings* stencil) {
    GrPaint paint;
    paint.setColor4f(color);
    paint.setXPFactory(GrXPFactory::FromBlendMode(SkBlendMode::kSrc));
    GrQuad quad(rect);
    DrawQuad drawQuad{quad, quad, GrQuadAAFlags::kAll};
    auto op = FillRectOp::Make(rContext, std::move(paint), GrAAType::kMSAA, &drawQuad, stencil);
    this->addAtlasDrawOp(std::move(op), *rContext->priv().caps());
}

void AtlasRenderTask::addAtlasDrawOp(GrOp::Owner op, const GrCaps& caps) {
    SkASSERT(!this->isClosed());
    auto drawOp = static_cast<GrDrawOp*>(op.get());
    SkDEBUGCODE(drawOp->fAddDrawOpCalled = true;)
    auto processorAnalysis = drawOp->finalize(caps, nullptr,
                                              GrColorTypeClampType(fDynamicAtlas->colorType()));
    SkASSERT(!processorAnalysis.requiresDstTexture());
    SkASSERT(!processorAnalysis.usesNonCoherentHWBlending());
    drawOp->setClippedBounds(drawOp->bounds());
    this->recordOp(std::move(op), true, processorAnalysis, nullptr, nullptr, caps);
}

GrRenderTask::ExecutionResult AtlasRenderTask::onExecute(GrOpFlushState* flushState) {
    ExecutionResult result = this->OpsTask::onExecute(flushState);
    if (!result.fAllTasksSuccessful) {
        return result;
    }
    if (this->target(0)->requiresManualMSAAResolve()) {
        auto nativeRect = GrNativeRect::MakeIRectRelativeTo(
                GrDynamicAtlas::kTextureOrigin,
                this->target(0)->backingStoreDimensions().height(),
                SkIRect::MakeSize(fDynamicAtlas->drawBounds()));
        flushState->gpu()->resolveRenderTarget(this->target(0)->peekRenderTarget(), nativeRect);
        result.accum(ExecutionResult::RanAndSucceeded());
    }
    return result;
}

}  // namespace skgpu::ganesh

// ============================================================================
// 4. DrawAtlasPathOp.cpp
// ============================================================================

namespace {

class DrawAtlasPathShader : public GrGeometryProcessor {
public:
    DrawAtlasPathShader(bool usesLocalCoords,
                        const skgpu::ganesh::AtlasInstancedHelper* atlasHelper,
                        const GrShaderCaps& shaderCaps)
            : GrGeometryProcessor(kDrawAtlasPathShader_ClassID)
            , fUsesLocalCoords(usesLocalCoords)
            , fAtlasHelper(atlasHelper)
            , fAtlasAccess(GrSamplerState::Filter::kNearest,
                           fAtlasHelper->proxy()->backendFormat(),
                           fAtlasHelper->atlasSwizzle()) {
        if (!shaderCaps.fVertexIDSupport) {
            constexpr static Attribute kUnitCoordAttrib(
                    "unitCoord", kFloat2_GrVertexAttribType, SkSLType::kFloat2);
            this->setVertexAttributesWithImplicitOffsets(&kUnitCoordAttrib, 1);
        }
        fAttribs.emplace_back("fillBounds", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
        if (fUsesLocalCoords) {
            fAttribs.emplace_back("affineMatrix", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
            fAttribs.emplace_back("translate", kFloat2_GrVertexAttribType, SkSLType::kFloat2);
        }
        SkASSERT(fAttribs.size() == this->colorAttribIdx());
        fAttribs.emplace_back("color", kFloat4_GrVertexAttribType, SkSLType::kHalf4);
        fAtlasHelper->appendInstanceAttribs(&fAttribs);
        SkASSERT(fAttribs.size() <= kMaxInstanceAttribs);
        this->setInstanceAttributesWithImplicitOffsets(fAttribs.data(), fAttribs.size());
        this->setTextureSamplerCnt(1);
    }

private:
    class Impl;

    int colorAttribIdx() const { return fUsesLocalCoords ? 3 : 1; }
    const char* name() const override { return "DrawAtlasPathShader"; }
    void addToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const override {
        b->addBits(1, fUsesLocalCoords, "localCoords");
        fAtlasHelper->getKeyBits(b);
    }
    const TextureSampler& onTextureSampler(int) const override { return fAtlasAccess; }
    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override;

    const bool fUsesLocalCoords;
    const skgpu::ganesh::AtlasInstancedHelper* const fAtlasHelper;
    TextureSampler fAtlasAccess;
    constexpr static int kMaxInstanceAttribs = 6;
    STArray<kMaxInstanceAttribs, GrGeometryProcessor::Attribute> fAttribs;
};

class DrawAtlasPathShader::Impl : public ProgramImpl {
public:
    void setData(const GrGLSLProgramDataManager& pdman,
                 const GrShaderCaps&,
                 const GrGeometryProcessor& geomProc) override {
        auto* atlasHelper = geomProc.cast<DrawAtlasPathShader>().fAtlasHelper;
        atlasHelper->setUniformData(pdman, fAtlasAdjustUniform);
    }

private:
    void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
        const auto& shader = args.fGeomProc.cast<DrawAtlasPathShader>();
        args.fVaryingHandler->emitAttributes(shader);

        FfiOwnedString* vertSksl = skia_rs_ganesh_ops_path_draw_atlas_vertex_sksl(
                args.fShaderCaps->fVertexIDSupport, shader.fUsesLocalCoords);
        args.fVertBuilder->codeAppend(skia_rs_ganesh_ops_path_string_data(vertSksl));
        skia_rs_ganesh_ops_path_string_free(vertSksl);

        gpArgs->fPositionVar.set(SkSLType::kFloat2, "devCoord");
        if (shader.fUsesLocalCoords) {
            gpArgs->fLocalCoordVar.set(SkSLType::kFloat2, "localCoord");
        }

        args.fFragBuilder->codeAppendf("half4 %s = half4(1);", args.fOutputCoverage);
        shader.fAtlasHelper->injectShaderCode(args, gpArgs->fPositionVar, &fAtlasAdjustUniform);

        args.fFragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
        args.fVaryingHandler->addPassThroughAttribute(
                shader.fAttribs[shader.colorAttribIdx()].asShaderVar(),
                args.fOutputColor,
                GrGLSLVaryingHandler::Interpolation::kCanBeFlat);
    }

    GrGLSLUniformHandler::UniformHandle fAtlasAdjustUniform;
};

std::unique_ptr<GrGeometryProcessor::ProgramImpl> DrawAtlasPathShader::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

}  // namespace

namespace skgpu::ganesh {

GrProcessorSet::Analysis DrawAtlasPathOp::finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                                   GrClampType clampType) {
    const GrProcessorSet::Analysis& analysis = fProcessors.finalize(
            fHeadInstance->fColor, GrProcessorAnalysisCoverage::kSingleChannel, clip,
            &GrUserStencilSettings::kUnused, caps, clampType, &fHeadInstance->fColor);
    fUsesLocalCoords = analysis.usesLocalCoords();
    return analysis;
}

GrOp::CombineResult DrawAtlasPathOp::onCombineIfPossible(GrOp* op, SkArenaAlloc*, const GrCaps&) {
    auto that = op->cast<DrawAtlasPathOp>();
    if (!fAtlasHelper.isCompatible(that->fAtlasHelper) || fProcessors != that->fProcessors) {
        return CombineResult::kCannotCombine;
    }
    SkASSERT(fUsesLocalCoords == that->fUsesLocalCoords);
    *fTailInstance = that->fHeadInstance;
    fTailInstance = that->fTailInstance;
    fInstanceCount += that->fInstanceCount;
    return CombineResult::kMerged;
}

void DrawAtlasPathOp::prepareProgram(const GrCaps& caps, SkArenaAlloc* arena,
                                     const GrSurfaceProxyView& writeView, bool usesMSAASurface,
                                     GrAppliedClip&& appliedClip,
                                     const GrDstProxyView& dstProxyView,
                                     GrXferBarrierFlags renderPassXferBarriers,
                                     GrLoadOp colorLoadOp) {
    SkASSERT(!fProgram);
    GrPipeline::InitArgs initArgs;
    initArgs.fCaps = &caps;
    initArgs.fDstProxyView = dstProxyView;
    initArgs.fWriteSwizzle = writeView.swizzle();
    auto pipeline = arena->make<GrPipeline>(initArgs, std::move(fProcessors),
                                            std::move(appliedClip));
    auto shader = arena->make<DrawAtlasPathShader>(fUsesLocalCoords, &fAtlasHelper,
                                                   *caps.shaderCaps());
    fProgram = arena->make<GrProgramInfo>(caps, writeView, usesMSAASurface, pipeline,
                                          &GrUserStencilSettings::kUnused, shader,
                                          GrPrimitiveType::kTriangleStrip,
                                          renderPassXferBarriers, colorLoadOp);
}

void DrawAtlasPathOp::onPrePrepare(GrRecordingContext* rContext,
                                   const GrSurfaceProxyView& writeView,
                                   GrAppliedClip* appliedClip, const GrDstProxyView& dstProxyView,
                                   GrXferBarrierFlags renderPassXferBarriers,
                                   GrLoadOp colorLoadOp) {
    bool usesMSAASurface = writeView.asRenderTargetProxy()->numSamples() > 1;
    this->prepareProgram(*rContext->priv().caps(), rContext->priv().recordTimeAllocator(),
                         writeView, usesMSAASurface, std::move(*appliedClip), dstProxyView,
                         renderPassXferBarriers, colorLoadOp);
    SkASSERT(fProgram);
    rContext->priv().recordProgramInfo(fProgram);
}

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gUnitQuadBufferKey);

bool DrawAtlasPathOp::onPrepare(GrOpFlushState* flushState) {
    if (!fProgram) {
        this->prepareProgram(flushState->caps(), flushState->allocator(), flushState->writeView(),
                             flushState->usesMSAASurface(), flushState->detachAppliedClip(),
                             flushState->dstProxyView(), flushState->renderPassBarriers(),
                             flushState->colorLoadOp());
        if (!fProgram) {
            return false;
        }
    }

    if (VertexWriter instanceWriter = flushState->makeVertexWriter(
                fProgram->geomProc().instanceStride(), fInstanceCount, &fInstanceBuffer,
                &fBaseInstance)) SK_LIKELY {
        for (const Instance* i = fHeadInstance; i; i = i->fNext) {
            instanceWriter << SkRect::Make(i->fFillBounds)
                           << VertexWriter::If(fUsesLocalCoords,
                                               i->fLocalToDeviceIfUsingLocalCoords)
                           << i->fColor;
            fAtlasHelper.writeInstanceData(&instanceWriter, &i->fAtlasInstance);
        }
    } else {
        return false;
    }

    if (!flushState->caps().shaderCaps()->fVertexIDSupport) {
        constexpr static SkPoint kUnitQuad[4] = {{0, 0}, {0, 1}, {1, 0}, {1, 1}};
        SKGPU_DEFINE_STATIC_UNIQUE_KEY(gUnitQuadBufferKey);
        fVertexBufferIfNoIDSupport = flushState->resourceProvider()->findOrMakeStaticBuffer(
                GrGpuBufferType::kVertex, sizeof(kUnitQuad), kUnitQuad, gUnitQuadBufferKey);
        if (!fVertexBufferIfNoIDSupport) {
            return false;
        }
    }
    return true;
}

bool DrawAtlasPathOp::onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) {
    if (!fProgram || (fProgram->geomProc().hasVertexAttributes() && !fVertexBufferIfNoIDSupport)) {
        return false;
    }
    flushState->bindPipelineAndScissorClip(*fProgram, this->bounds());
    flushState->bindTextures(fProgram->geomProc(), *fAtlasHelper.proxy(), fProgram->pipeline());
    flushState->bindBuffers(nullptr, std::move(fInstanceBuffer), fVertexBufferIfNoIDSupport);
    return flushState->drawInstanced(fInstanceCount, fBaseInstance, 4, 0);
}

}  // namespace skgpu::ganesh
