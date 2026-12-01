/*
 * Safe Rust bridge for Phase 4A.10 (`skia-rs-ganesh-ops-path`):
 *   - src/gpu/ganesh/ops/SmallPathShapeData.cpp
 *   - src/gpu/ganesh/ops/SmallPathAtlasMgr.cpp
 *   - src/gpu/ganesh/ops/SmallPathRenderer.cpp
 */

#include "src/gpu/ganesh/ops/SmallPathShapeData.h"
#include "src/gpu/ganesh/ops/SmallPathAtlasMgr.h"
#include "src/gpu/ganesh/ops/SmallPathRenderer.h"

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)

#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkIDChangeListener.h"
#include "include/private/SkLog.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMath.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkAutoPixmapStorage.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDistanceFieldGen.h"
#include "src/core/SkDraw.h"
#include "src/core/SkRasterClip.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/MaskFormat.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrAuditTrail.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrDeferredUpload.h"
#include "src/gpu/ganesh/GrDistanceFieldGenFromVector.h"
#include "src/gpu/ganesh/GrDrawOpAtlas.h"
#include "src/gpu/ganesh/GrDrawOpTest.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrBitmapTextGeoProc.h"
#include "src/gpu/ganesh/effects/GrDistanceFieldGeoProc.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/ops/GrMeshDrawOp.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelperWithStencil.h"

#if defined(GPU_TEST_UTILS)
#include "src/core/SkRandom.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#endif

#include <cstddef>
#include <cstdint>
#include <utility>

using namespace skia_private;

namespace {

struct FfiDfMipParams {
    int32_t ceil_desired_dimension;
    float scale;
};

}  // namespace

extern "C" {

void skia_rs_ganesh_ops_path_small_sdf_key_header(uint32_t dim, uint32_t* out_words2);
void skia_rs_ganesh_ops_path_small_bm_key_header(const float* ctm9, uint32_t* out_words6);

uint32_t skia_rs_ganesh_ops_path_small_can_draw(
        bool shader_derivative_support, bool has_unstyled_key, bool is_simple_fill,
        uint32_t aa_type, bool inverse_filled, const SkRect* styled_bounds, const float* view_m9);

bool skia_rs_ganesh_ops_path_small_use_df(
        const SkRect* op_bounds, bool has_perspective, bool force_always_df);

uint32_t skia_rs_ganesh_ops_path_small_df_flags(
        const float* ctm9, bool gamma_correct, bool wide_color);

void skia_rs_ganesh_ops_path_small_df_mip(
        const SkRect* shape_bounds, const float* view_m9, FfiDfMipParams* out_mip);

void skia_rs_ganesh_ops_path_small_df_layout(
        const SkRect* shape_bounds, float scale,
        SkIRect* out_dev_path_bounds, SkIRect* out_df_bounds,
        float* out_draw_m9, SkRect* out_draw_bounds);

bool skia_rs_ganesh_ops_path_small_bm_layout(
        const SkRect* shape_bounds, const float* ctm9,
        SkIRect* out_dev_path_bounds, float* out_draw_m9, SkRect* out_draw_bounds);

void skia_rs_ganesh_ops_path_small_df_quad_positions(
        const SkRect* shape_bounds, const float* ctm9, SkPoint3* out_pts4);

void skia_rs_ganesh_ops_path_small_bm_translated_bounds(
        const SkRect* shape_bounds, const float* ctm9, SkRect* out_rect);

bool skia_rs_ganesh_ops_path_small_can_combine(
        bool helper_compatible, bool this_uses_df, bool that_uses_df,
        bool uses_local_coords, const float* this_ctm9, const float* that_ctm9);

}  // extern "C"

// ============================================================================
// 1. SmallPathShapeData.cpp
// ============================================================================

namespace skgpu::ganesh {

SmallPathShapeDataKey::SmallPathShapeDataKey(const GrStyledShape& shape, uint32_t dim) {
    SkASSERT(shape.style().isSimpleFill());
    SkASSERT(shape.hasUnstyledKey());
    int shapeKeySize = shape.unstyledKeySize();
    fKey.reset(2 + shapeKeySize);
    skia_rs_ganesh_ops_path_small_sdf_key_header(dim, fKey.get());
    shape.writeUnstyledKey(&fKey[2]);
}

SmallPathShapeDataKey::SmallPathShapeDataKey(const GrStyledShape& shape, const SkMatrix& ctm) {
    SkASSERT(shape.style().isSimpleFill());
    SkASSERT(shape.hasUnstyledKey());
    int shapeKeySize = shape.unstyledKeySize();
    fKey.reset(6 + shapeKeySize);
    float m9[9];
    ctm.get9(m9);
    skia_rs_ganesh_ops_path_small_bm_key_header(m9, fKey.get());
    shape.writeUnstyledKey(&fKey[6]);
}

// ============================================================================
// 2. SmallPathAtlasMgr.cpp
// ============================================================================

SmallPathAtlasMgr::SmallPathAtlasMgr() {}

SmallPathAtlasMgr::~SmallPathAtlasMgr() {
    this->reset();
}

void SmallPathAtlasMgr::reset() {
    ShapeDataList::Iter iter;
    iter.init(fShapeList, ShapeDataList::Iter::kHead_IterStart);
    SmallPathShapeData* shapeData;
    while ((shapeData = iter.get())) {
        iter.next();
        delete shapeData;
    }
    fShapeList.reset();
    fShapeCache.reset();
    fAtlas = nullptr;
}

bool SmallPathAtlasMgr::initAtlas(GrProxyProvider* proxyProvider, const GrCaps* caps) {
    if (fAtlas) {
        return true;
    }
    static constexpr size_t kMaxAtlasTextureBytes = 2048 * 2048;
    static constexpr size_t kPlotWidth = 512;
    static constexpr size_t kPlotHeight = 256;

    GrColorType atlasColorType = GrColorType::kAlpha_8;
    const GrBackendFormat format = caps->getDefaultBackendFormat(atlasColorType,
                                                                 GrRenderable::kNo);
    GrDrawOpAtlasConfig atlasConfig(caps->maxTextureSize(), kMaxAtlasTextureBytes);
    SkISize size = atlasConfig.atlasDimensions(MaskFormat::kA8);
    fAtlas = GrDrawOpAtlas::Make(proxyProvider, format,
                                 GrColorTypeToSkColorType(atlasColorType),
                                 GrColorTypeBytesPerPixel(atlasColorType),
                                 size.width(), size.height(),
                                 kPlotWidth, kPlotHeight, this,
                                 GrDrawOpAtlas::AllowMultitexturing::kYes,
                                 this,
                                 /*label=*/"SmallPathAtlas");
    return SkToBool(fAtlas);
}

void SmallPathAtlasMgr::deleteCacheEntry(SmallPathShapeData* shapeData) {
    fShapeCache.remove(shapeData->fKey);
    fShapeList.remove(shapeData);
    delete shapeData;
}

SmallPathShapeData* SmallPathAtlasMgr::findOrCreate(const SmallPathShapeDataKey& key,
                                                    const GrStyledShape& shape) {
    auto shapeData = fShapeCache.find(key);
    if (shapeData && shapeData->fIDChangeListener->hasChanged()) {
        this->deleteCacheEntry(shapeData);
        shapeData = nullptr;
    }
    if (!shapeData) {
        shapeData = new SmallPathShapeData(key);
        shape.addGenIDChangeListener(shapeData->fIDChangeListener);
        fShapeCache.add(shapeData);
        fShapeList.addToTail(shapeData);
    } else if (!fAtlas->hasID(shapeData->fAtlasLocator.plotLocator())) {
        shapeData->fAtlasLocator.invalidatePlotLocator();
    }
    return shapeData;
}

SmallPathShapeData* SmallPathAtlasMgr::findOrCreate(const GrStyledShape& shape,
                                                    int desiredDimension) {
    SmallPathShapeDataKey key(shape, desiredDimension);
    return this->findOrCreate(key, shape);
}

SmallPathShapeData* SmallPathAtlasMgr::findOrCreate(const GrStyledShape& shape,
                                                    const SkMatrix& ctm) {
    SmallPathShapeDataKey key(shape, ctm);
    return this->findOrCreate(key, shape);
}

GrDrawOpAtlas::ErrorCode SmallPathAtlasMgr::addToAtlas(GrResourceProvider* resourceProvider,
                                                       GrDeferredUploadTarget* target,
                                                       int width, int height,
                                                       const void* image,
                                                       GrAtlasLocator* locator) {
    return fAtlas->addToAtlas(resourceProvider, target, width, height, image, locator);
}

void SmallPathAtlasMgr::setUseToken(SmallPathShapeData* shapeData, skgpu::Token token) {
    fAtlas->setLastUseToken(shapeData->fAtlasLocator, token);
}

void SmallPathAtlasMgr::evict(GrPlotLocator plotLocator) {
    ShapeDataList::Iter iter;
    iter.init(fShapeList, ShapeDataList::Iter::kHead_IterStart);
    SmallPathShapeData* shapeData;
    while ((shapeData = iter.get())) {
        iter.next();
        if (plotLocator == shapeData->fAtlasLocator.plotLocator()) {
            fShapeCache.remove(shapeData->fKey);
            fShapeList.remove(shapeData);
            delete shapeData;
        }
    }
}

// ============================================================================
// 3. SmallPathRenderer.cpp
// ============================================================================

namespace {

class SmallPathOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelperWithStencil;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const GrStyledShape& shape,
                            const SkMatrix& viewMatrix,
                            bool gammaCorrect,
                            const GrUserStencilSettings* stencilSettings) {
        return Helper::FactoryHelper<SmallPathOp>(context, std::move(paint), shape, viewMatrix,
                                                  gammaCorrect, stencilSettings);
    }

    SmallPathOp(GrProcessorSet* processorSet, const SkPMColor4f& color, const GrStyledShape& shape,
                const SkMatrix& viewMatrix, bool gammaCorrect,
                const GrUserStencilSettings* stencilSettings)
            : INHERITED(ClassID())
            , fHelper(processorSet, GrAAType::kCoverage, stencilSettings) {
        SkASSERT(shape.hasUnstyledKey());
        this->setTransformedBounds(shape.bounds(), viewMatrix, HasAABloat::kYes, IsHairline::kNo);

        const bool forceAlwaysDF =
#if (defined(SK_BUILD_FOR_ANDROID) && !defined(SK_BUILD_FOR_ANDROID_FRAMEWORK)) || \
        defined(SK_GANESH_SMALL_PATH_DISTANCE_FIELD_ALWAYS)
                true;
#else
                false;
#endif
        SkRect opBounds = this->bounds();
        fUsesDistanceField = skia_rs_ganesh_ops_path_small_use_df(
                &opBounds, viewMatrix.hasPerspective(), forceAlwaysDF);
        fShapes.emplace_back(Entry{color, shape, viewMatrix});
        fGammaCorrect = gammaCorrect;
    }

    const char* name() const override { return "SmallPathOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        fHelper.visitProxies(func);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(caps, clip, clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel,
                                          &fShapes.front().fColor, &fWideColor);
    }

private:
    struct FlushInfo {
        SK_ONLY_STACK_ALLOCATABLE;
        sk_sp<const GrBuffer> fVertexBuffer;
        sk_sp<const GrBuffer> fIndexBuffer;
        GrGeometryProcessor* fGeometryProcessor;
        const GrSurfaceProxy** fPrimProcProxies;
        int fVertexOffset;
        int fInstancesToFlush;
    };

    GrProgramInfo* programInfo() override { return nullptr; }
    void onCreateProgramInfo(const GrCaps*, SkArenaAlloc*, const GrSurfaceProxyView&, bool,
                             GrAppliedClip&&, const GrDstProxyView&, GrXferBarrierFlags,
                             GrLoadOp) override {}
    void onPrePrepareDraws(GrRecordingContext*, const GrSurfaceProxyView&, GrAppliedClip*,
                           const GrDstProxyView&, GrXferBarrierFlags, GrLoadOp) override {}

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        int instanceCount = fShapes.size();
        auto atlasMgr = target->smallPathAtlasManager();
        if (!atlasMgr) {
            return false;
        }

        static constexpr int kMaxTextures = GrDistanceFieldPathGeoProc::kMaxTextures;
        static_assert(GrBitmapTextGeoProc::kMaxTextures == kMaxTextures);

        FlushInfo flushInfo;
        flushInfo.fPrimProcProxies = target->allocPrimProcProxyPtrs(kMaxTextures);

        int numActiveProxies;
        const GrSurfaceProxyView* views = atlasMgr->getViews(&numActiveProxies);
        for (int i = 0; i < numActiveProxies; ++i) {
            flushInfo.fPrimProcProxies[i] = views[i].proxy();
            target->sampledProxyArray()->push_back(views[i].proxy());
        }

        const SkMatrix& ctm = fShapes[0].fViewMatrix;
        SkMatrix invert;
        if (fHelper.usesLocalCoords()) {
            if (!ctm.invert(&invert)) {
                return true;
            }
        }
        if (fUsesDistanceField) {
            float ctm9[9];
            ctm.get9(ctm9);
            uint32_t flags = skia_rs_ganesh_ops_path_small_df_flags(ctm9, fGammaCorrect, fWideColor);
            flushInfo.fGeometryProcessor = GrDistanceFieldPathGeoProc::Make(
                    target->allocator(), *target->caps().shaderCaps(),
                    views, numActiveProxies, GrSamplerState::Filter::kLinear,
                    invert, flags);
        } else {
            flushInfo.fGeometryProcessor = GrBitmapTextGeoProc::Make(
                    target->allocator(), *target->caps().shaderCaps(), this->color(), fWideColor,
                    nullptr, views, numActiveProxies, GrSamplerState::Filter::kNearest,
                    MaskFormat::kA8, invert, false);
        }

        const size_t kVertexStride = flushInfo.fGeometryProcessor->vertexStride();
        if (instanceCount > SK_MaxS32 / GrResourceProvider::NumVertsPerNonAAQuad()) {
            return false;
        }
        VertexWriter vertices = target->makeVertexWriter(
                kVertexStride, GrResourceProvider::NumVertsPerNonAAQuad() * instanceCount,
                &flushInfo.fVertexBuffer, &flushInfo.fVertexOffset);
        flushInfo.fIndexBuffer = target->resourceProvider()->refNonAAQuadIndexBuffer();
        if (!vertices || !flushInfo.fIndexBuffer) SK_UNLIKELY {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }

        flushInfo.fInstancesToFlush = 0;
        for (int i = 0; i < instanceCount; ++i) {
            const Entry& args = fShapes[i];
            SmallPathShapeData* shapeData;
            if (fUsesDistanceField) {
                SkRect sb = args.fShape.bounds();
                float vm9[9];
                args.fViewMatrix.get9(vm9);
                FfiDfMipParams mip{};
                skia_rs_ganesh_ops_path_small_df_mip(&sb, vm9, &mip);
                shapeData = atlasMgr->findOrCreate(args.fShape, mip.ceil_desired_dimension);
                if (!shapeData->fAtlasLocator.plotLocator().isValid()) {
                    if (!this->addDFPathToAtlas(target, &flushInfo, atlasMgr, shapeData,
                                                args.fShape, mip.ceil_desired_dimension,
                                                mip.scale)) {
                        atlasMgr->deleteCacheEntry(shapeData);
                        continue;
                    }
                }
            } else {
                shapeData = atlasMgr->findOrCreate(args.fShape, args.fViewMatrix);
                if (!shapeData->fAtlasLocator.plotLocator().isValid()) {
                    if (!this->addBMPathToAtlas(target, &flushInfo, atlasMgr, shapeData,
                                                args.fShape, args.fViewMatrix)) {
                        atlasMgr->deleteCacheEntry(shapeData);
                        continue;
                    }
                }
            }

            auto uploadTarget = target->deferredUploadTarget();
            atlasMgr->setUseToken(shapeData, uploadTarget->tokenTracker()->nextDrawToken());
            this->writePathVertices(vertices, VertexColor(args.fColor, fWideColor),
                                    args.fViewMatrix, shapeData);
            flushInfo.fInstancesToFlush++;
        }

        this->flush(target, &flushInfo);
        return true;
    }

    bool addToAtlasWithRetry(GrMeshDrawTarget* target,
                             FlushInfo* flushInfo,
                             SmallPathAtlasMgr* atlasMgr,
                             int width, int height,
                             const void* image,
                             const SkRect& bounds,
                             int srcInset,
                             SmallPathShapeData* shapeData) const {
        auto resourceProvider = target->resourceProvider();
        auto uploadTarget = target->deferredUploadTarget();
        auto code = atlasMgr->addToAtlas(resourceProvider, uploadTarget, width, height,
                                         image, &shapeData->fAtlasLocator);
        if (GrDrawOpAtlas::ErrorCode::kError == code) {
            return false;
        }
        if (GrDrawOpAtlas::ErrorCode::kTryAgain == code) {
            this->flush(target, flushInfo);
            code = atlasMgr->addToAtlas(resourceProvider, uploadTarget, width, height,
                                        image, &shapeData->fAtlasLocator);
        }
        shapeData->fAtlasLocator.insetSrc(srcInset);
        shapeData->fBounds = bounds;
        return GrDrawOpAtlas::ErrorCode::kSucceeded == code;
    }

    bool addDFPathToAtlas(GrMeshDrawTarget* target,
                          FlushInfo* flushInfo,
                          SmallPathAtlasMgr* atlasMgr,
                          SmallPathShapeData* shapeData,
                          const GrStyledShape& shape,
                          uint32_t /*dimension*/,
                          SkScalar scale) const {
        SkRect sb = shape.bounds();
        SkIRect devPathBounds, dfBounds;
        float drawM9[9];
        SkRect drawBounds;
        skia_rs_ganesh_ops_path_small_df_layout(
                &sb, scale, &devPathBounds, &dfBounds, drawM9, &drawBounds);
        SkMatrix drawMatrix;
        drawMatrix.set9(drawM9);

        int width = dfBounds.width();
        int height = dfBounds.height();
        SkAutoSMalloc<1024> dfStorage(width * height * sizeof(unsigned char));

        SkPath path = shape.asPath();
        bool succeed = GrGenerateDistanceFieldFromPath(
                static_cast<unsigned char*>(dfStorage.get()),
                path, drawMatrix, width, height, width * sizeof(unsigned char));
        if (!succeed) {
            SkAutoPixmapStorage dst;
            if (!dst.tryAlloc(SkImageInfo::MakeA8(devPathBounds.width(), devPathBounds.height()))) {
                return false;
            }
            sk_bzero(dst.writable_addr(), dst.computeByteSize());
            SkPaint paint;
            paint.setStyle(SkPaint::kFill_Style);
            paint.setAntiAlias(true);
            skcpu::Draw draw;
            SkRasterClip rasterClip;
            rasterClip.setRect(devPathBounds);
            draw.fRC = &rasterClip;
            draw.fCTM = &drawMatrix;
            draw.fDst = dst;
            draw.drawPathCoverage(path, paint);
            SkGenerateDistanceFieldFromA8Image(
                    static_cast<unsigned char*>(dfStorage.get()),
                    static_cast<const unsigned char*>(dst.addr()),
                    dst.width(), dst.height(), dst.rowBytes());
        }

        return this->addToAtlasWithRetry(target, flushInfo, atlasMgr,
                                         width, height, dfStorage.get(),
                                         drawBounds, SK_DistanceFieldPad, shapeData);
    }

    bool addBMPathToAtlas(GrMeshDrawTarget* target,
                          FlushInfo* flushInfo,
                          SmallPathAtlasMgr* atlasMgr,
                          SmallPathShapeData* shapeData,
                          const GrStyledShape& shape,
                          const SkMatrix& ctm) const {
        SkRect sb = shape.bounds();
        float ctm9[9], drawM9[9];
        ctm.get9(ctm9);
        SkIRect devPathBounds;
        SkRect drawBounds;
        if (!skia_rs_ganesh_ops_path_small_bm_layout(
                    &sb, ctm9, &devPathBounds, drawM9, &drawBounds)) {
            return false;
        }
        SkMatrix drawMatrix;
        drawMatrix.set9(drawM9);

        SkPath path = shape.asPath();
        SkAutoPixmapStorage dst;
        if (!dst.tryAlloc(SkImageInfo::MakeA8(devPathBounds.width(), devPathBounds.height()))) {
            return false;
        }
        sk_bzero(dst.writable_addr(), dst.computeByteSize());

        SkPaint paint;
        paint.setStyle(SkPaint::kFill_Style);
        paint.setAntiAlias(true);
        skcpu::Draw draw;
        SkRasterClip rasterClip;
        rasterClip.setRect(devPathBounds);
        draw.fRC = &rasterClip;
        draw.fCTM = &drawMatrix;
        draw.fDst = dst;
        draw.drawPathCoverage(path, paint);

        return this->addToAtlasWithRetry(target, flushInfo, atlasMgr,
                                         dst.width(), dst.height(), dst.addr(),
                                         drawBounds, 0, shapeData);
    }

    void writePathVertices(VertexWriter& vertices,
                           const VertexColor& color,
                           const SkMatrix& ctm,
                           const SmallPathShapeData* shapeData) const {
        auto texCoords = VertexWriter::TriStripFromUVs(shapeData->fAtlasLocator.getUVs());
        float ctm9[9];
        ctm.get9(ctm9);
        if (fUsesDistanceField) {
            SkPoint3 out[4];
            skia_rs_ganesh_ops_path_small_df_quad_positions(&shapeData->fBounds, ctm9, out);
            vertices << out[0] << color << texCoords.l << texCoords.t;
            vertices << out[3] << color << texCoords.l << texCoords.b;
            vertices << out[1] << color << texCoords.r << texCoords.t;
            vertices << out[2] << color << texCoords.r << texCoords.b;
        } else {
            SkRect translatedBounds;
            skia_rs_ganesh_ops_path_small_bm_translated_bounds(
                    &shapeData->fBounds, ctm9, &translatedBounds);
            vertices.writeQuad(VertexWriter::TriStripFromRect(translatedBounds),
                               color, texCoords);
        }
    }

    void flush(GrMeshDrawTarget* target, FlushInfo* flushInfo) const {
        auto atlasMgr = target->smallPathAtlasManager();
        if (!atlasMgr) return;
        int numActiveProxies;
        const GrSurfaceProxyView* views = atlasMgr->getViews(&numActiveProxies);
        GrGeometryProcessor* gp = flushInfo->fGeometryProcessor;
        if (gp->numTextureSamplers() != numActiveProxies) {
            for (int i = gp->numTextureSamplers(); i < numActiveProxies; ++i) {
                flushInfo->fPrimProcProxies[i] = views[i].proxy();
                target->sampledProxyArray()->push_back(views[i].proxy());
            }
            if (fUsesDistanceField) {
                reinterpret_cast<GrDistanceFieldPathGeoProc*>(gp)->addNewViews(
                        views, numActiveProxies, GrSamplerState::Filter::kLinear);
            } else {
                reinterpret_cast<GrBitmapTextGeoProc*>(gp)->addNewViews(
                        views, numActiveProxies, GrSamplerState::Filter::kNearest);
            }
        }
        if (flushInfo->fInstancesToFlush) {
            GrSimpleMesh* mesh = target->allocMesh();
            mesh->setIndexedPatterned(flushInfo->fIndexBuffer,
                                      GrResourceProvider::NumIndicesPerNonAAQuad(),
                                      flushInfo->fInstancesToFlush,
                                      GrResourceProvider::MaxNumNonAAQuads(),
                                      flushInfo->fVertexBuffer,
                                      GrResourceProvider::NumVertsPerNonAAQuad(),
                                      flushInfo->fVertexOffset);
            target->recordDraw(flushInfo->fGeometryProcessor, mesh, 1, flushInfo->fPrimProcProxies,
                               GrPrimitiveType::kTriangles);
            flushInfo->fVertexOffset += GrResourceProvider::NumVertsPerNonAAQuad() *
                                        flushInfo->fInstancesToFlush;
            flushInfo->fInstancesToFlush = 0;
        }
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        auto pipeline = fHelper.createPipeline(flushState);
        return flushState->executeDrawsAndUploadsForMeshDrawOp(
                this, chainBounds, pipeline, fHelper.stencilSettings());
    }

    const SkPMColor4f& color() const { return fShapes[0].fColor; }
    bool usesDistanceField() const { return fUsesDistanceField; }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        SmallPathOp* that = t->cast<SmallPathOp>();
        bool helperCompat = fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds());
        float ma[9], mb[9];
        this->fShapes[0].fViewMatrix.get9(ma);
        that->fShapes[0].fViewMatrix.get9(mb);
        if (!skia_rs_ganesh_ops_path_small_can_combine(
                    helperCompat, this->usesDistanceField(), that->usesDistanceField(),
                    fHelper.usesLocalCoords(), ma, mb)) {
            return CombineResult::kCannotCombine;
        }
        fShapes.push_back_n(that->fShapes.size(), that->fShapes.begin());
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (const auto& geo : fShapes) {
            string.appendf("Color: 0x%08x\n", geo.fColor.toBytes_RGBA());
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    bool fUsesDistanceField;
    struct Entry {
        SkPMColor4f fColor;
        GrStyledShape fShape;
        SkMatrix fViewMatrix;
    };
    STArray<1, Entry> fShapes;
    Helper fHelper;
    bool fGammaCorrect;
    bool fWideColor;

    using INHERITED = GrMeshDrawOp;
};

}  // namespace

PathRenderer::CanDrawPath SmallPathRenderer::onCanDrawPath(const CanDrawPathArgs& args) const {
    SkRect sb = args.fShape->styledBounds();
    float vm9[9];
    args.fViewMatrix->get9(vm9);
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_small_can_draw(
            args.fCaps->shaderCaps()->fShaderDerivativeSupport,
            args.fShape->hasUnstyledKey(),
            args.fShape->style().isSimpleFill(),
            static_cast<uint32_t>(args.fAAType),
            args.fShape->inverseFilled(),
            &sb,
            vm9));
}

bool SmallPathRenderer::onDrawPath(const DrawPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "SmallPathRenderer::onDrawPath");
    SkASSERT(!args.fShape->isEmpty());
    SkASSERT(args.fShape->hasUnstyledKey());
    GrOp::Owner op = SmallPathOp::Make(
            args.fContext, std::move(args.fPaint), *args.fShape, *args.fViewMatrix,
            args.fGammaCorrect, args.fUserStencilSettings);
    args.fSurfaceDrawContext->addDrawOp(args.fClip, std::move(op));
    return true;
}

}  // namespace skgpu::ganesh

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(SmallPathOp) {
    SkMatrix viewMatrix = GrTest::TestMatrix(random);
    bool gammaCorrect = random->nextBool();
    GrStyledShape shape(GrTest::TestPath(random), GrStyle::SimpleFill());
    return skgpu::ganesh::SmallPathOp::Make(context,
                                            std::move(paint),
                                            shape,
                                            viewMatrix,
                                            gammaCorrect,
                                            GrGetRandomStencil(random, context));
}
#endif

#endif  // SK_ENABLE_OPTIMIZE_SIZE
