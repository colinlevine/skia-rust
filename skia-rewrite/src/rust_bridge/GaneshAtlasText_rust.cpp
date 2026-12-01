/*
 * Safe Rust bridge for Phase 4A Module P4.11 (`skia-rs-ganesh-atlas-text`) — Ganesh Text files:
 *   src/gpu/ganesh/ops/AtlasTextOp.cpp
 *   src/gpu/ganesh/text/GlyphData.cpp
 *   src/gpu/ganesh/text/GrAtlasManager.cpp
 *   src/gpu/ganesh/text/TextStrike.cpp
 * (GN target :gpu)
 */

#include "include/core/SkColorType.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTLogic.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkDistanceFieldGen.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkPaintPriv.h"
#include "src/core/SkStrike.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/ganesh/GrAtlasTypes.h"
#include "src/gpu/ganesh/GrBufferAllocPool.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClip.h"
#include "src/gpu/ganesh/GrColor.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrDeferredUpload.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrBitmapTextGeoProc.h"
#include "src/gpu/ganesh/effects/GrDistanceFieldGeoProc.h"
#include "src/gpu/ganesh/ops/AtlasTextOp.h"
#include "src/gpu/ganesh/ops/GrDrawOp.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.h"
#include "src/gpu/ganesh/text/GlyphData.h"
#include "src/gpu/ganesh/text/GrAtlasManager.h"
#include "src/gpu/ganesh/text/TextStrike.h"
#include "src/text/gpu/DistanceFieldAdjustTable.h"
#include "src/text/gpu/GlyphUtils.h"
#include "src/text/gpu/GlyphVector.h"
#include "src/text/gpu/StrikeCache.h"
#include "src/text/gpu/SubRunContainer.h"
#include "src/text/gpu/VertexFiller.h"

#if defined(SK_GAMMA_APPLY_TO_A8)
#include "include/private/SkCPUTypes.h"
#include "src/core/SkMaskGamma.h"
#endif

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <limits>
#include <new>
#include <tuple>
#include <utility>

namespace {

enum class RsPreClipEffect : int32_t {
    kClipped = 0,
    kUnclipped = 1,
    kClippedOut = 2,
};

struct RsPreClipSummary {
    bool has_clip;
    RsPreClipEffect effect;
    bool is_rect;
    bool is_aa;
    SkRect rect;
};

enum class RsClipMethod : int32_t {
    kClippedOut = 0,
    kUnclipped = 1,
    kGPUClipped = 2,
    kGeometryClipped = 3,
};

struct RsClipCalcResult {
    RsClipMethod method;
    SkIRect clip_rect;
};

struct RsSdfParameters {
    uint32_t mask_type;
    uint32_t dfgp_flags;
    bool use_gamma_correct_distance_table;
};

enum class RsProcessorCoverageKind : int32_t {
    kNone = 0,
    kSingleChannel = 1,
    kLCD = 2,
};

struct RsFinalizeSetup {
    bool color_is_unknown;
    RsProcessorCoverageKind coverage;
};

struct RsCombineCheckInput {
    uint32_t dfgp_flags_a;
    uint32_t dfgp_flags_b;
    uint32_t mask_type_a;
    uint32_t mask_type_b;
    bool uses_local_coords_a;
    bool uses_local_coords_b;
    bool needs_glyph_transform_a;
    bool needs_glyph_transform_b;
    bool has_perspective_a;
    bool has_perspective_b;
    bool use_gamma_correct_a;
    bool use_gamma_correct_b;
    int32_t glyph_src_padding_a;
    int32_t glyph_src_padding_b;
    bool processors_equal;
    SkMatrix draw_matrix_a;
    SkMatrix draw_matrix_b;
    uint32_t luminance_color_a;
    uint32_t luminance_color_b;
    float head_color_a[4];
    float head_color_b[4];
    int32_t num_glyphs_a;
    int32_t num_glyphs_b;
};

struct RsVertexBatchLimits {
    int32_t quad_size;
    int32_t max_quads_per_buffer;
};

struct RsGlyphPackPlan {
    bool valid;
    int32_t padding;
    int32_t width;
    int32_t height;
    int32_t bpp;
    int32_t row_bytes;
    size_t total_bytes;
    size_t dst_offset;
};

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkPoint) == 8);
static_assert(sizeof(SkRect) == 16);
static_assert(sizeof(SkIRect) == 16);

extern "C" {

// AtlasTextOp
uint32_t skia_rs_ganesh_atlas_text_op_mask_type(int32_t mask_format);
void skia_rs_ganesh_atlas_text_op_position_matrix(
        const SkMatrix* draw_matrix, float origin_x, float origin_y, SkMatrix* out);
void skia_rs_ganesh_atlas_text_op_calculate_clip(
        const RsPreClipSummary* pre_clip, const SkRect* device_bounds,
        const SkRect* glyph_bounds, RsClipCalcResult* out);
void skia_rs_ganesh_atlas_text_op_calculate_sdf_params(
        const SkMatrix* view_diff, int32_t pixel_geometry, bool is_linearly_blended,
        bool use_lcd_text, bool is_anti_aliased, RsSdfParameters* out);
void skia_rs_ganesh_atlas_text_op_finalize_setup(uint32_t mask_type, RsFinalizeSetup* out);
bool skia_rs_ganesh_atlas_text_op_can_combine(const RsCombineCheckInput* input);
bool skia_rs_ganesh_atlas_text_op_use_linear_filter(
        bool needs_glyph_transform, bool atlas_supports_bilerp, int32_t glyph_src_padding);
void skia_rs_ganesh_atlas_text_op_batch_limits(
        int32_t vertex_stride, int32_t default_buffer_size, RsVertexBatchLimits* out);
int32_t skia_rs_ganesh_atlas_text_op_max_glyphs_per_draw(size_t index_buffer_bytes);

// GlyphData
size_t skia_rs_ganesh_atlas_glyph_data_vertex_stride(int32_t mask_format, bool has_perspective);
bool skia_rs_ganesh_atlas_glyph_data_should_update_gen(
        bool success, int32_t begin, int32_t placed, int32_t total);
void skia_rs_ganesh_atlas_glyph_data_fill_direct(
        const uint16_t (*uvs)[4], const SkPoint* top_lefts, size_t count,
        int32_t mask_format, uint32_t color, float origin_x, float origin_y,
        bool has_clip, const SkIRect* clip, uint8_t* out_bytes, size_t out_len);
void skia_rs_ganesh_atlas_glyph_data_fill_2d(
        const uint16_t (*uvs)[4], const SkPoint* top_lefts, size_t count,
        int32_t mask_format, uint32_t color, const SkMatrix* view_diff,
        uint8_t* out_bytes, size_t out_len);
void skia_rs_ganesh_atlas_glyph_data_fill_3d(
        const uint16_t (*uvs)[4], const SkPoint* top_lefts, size_t count,
        int32_t mask_format, uint32_t color, const SkMatrix* view_diff,
        uint8_t* out_bytes, size_t out_len);

// GrAtlasManager
void skia_rs_ganesh_atlas_manager_plan_glyph_pack(
        int32_t glyph_w, int32_t glyph_h, int32_t src_padding, bool is_sdf,
        int32_t expected_mask_format, RsGlyphPackPlan* out);
bool skia_rs_ganesh_atlas_manager_pack_padded_glyph(
        const uint8_t* src, size_t src_len, int32_t glyph_w, int32_t glyph_h,
        size_t src_row_bytes, uint8_t src_sk_mask_format, int32_t expected_mask_format,
        const RsGlyphPackPlan* plan, uint8_t* dst_full, size_t dst_full_len,
        bool bgra_is_native);

// TextStrike
uint32_t skia_rs_ganesh_atlas_text_strike_hash_key(uint32_t raw_id);

}  // extern "C"

}  // namespace

// ============================================================================
// 5. ops/AtlasTextOp.cpp
// ============================================================================

namespace skgpu::ganesh {

using MaskFormat = skgpu::MaskFormat;

inline static constexpr int kVerticesPerGlyph = 4;
inline static constexpr int kIndicesPerGlyph = 6;

static thread_local void* gCache = nullptr;

void* AtlasTextOp::operator new(size_t s) {
    if (gCache != nullptr) {
        return std::exchange(gCache, nullptr);
    }
    return sk_malloc_throw(s);
}

void AtlasTextOp::operator delete(void* bytes) noexcept {
    if (gCache == nullptr) {
        gCache = bytes;
        return;
    }
    sk_free(bytes);
}

void AtlasTextOp::ClearCache() {
    sk_free(gCache);
    gCache = nullptr;
}

namespace {

SkPMColor4f calculate_colors(SurfaceDrawContext* sdc,
                             const SkPaint& paint,
                             const SkMatrix& matrix,
                             MaskFormat maskFormat,
                             GrPaint* grPaint) {
    if (maskFormat == MaskFormat::kARGB) {
        SkPaintToGrPaintReplaceShader(sdc, paint, matrix, nullptr, grPaint);
        float a = grPaint->getColor4f().fA;
        return {a, a, a, a};
    }
    SkPaintToGrPaint(sdc, paint, matrix, grPaint);
    return grPaint->getColor4f();
}

}  // namespace

std::tuple<const GrClip*, GrOp::Owner> AtlasTextOp::Make(SurfaceDrawContext* sdc,
                                                         const sktext::gpu::AtlasSubRun* subrun,
                                                         const GrClip* clip,
                                                         const SkMatrix& viewMatrix,
                                                         SkPoint drawOrigin,
                                                         const SkPaint& paint,
                                                         sk_sp<SkRefCnt>&& subRunStorage) {
    SkASSERT(subrun->glyphCount() != 0);
    SkMatrix positionMatrix;
    skia_rs_ganesh_atlas_text_op_position_matrix(
            &viewMatrix, drawOrigin.x(), drawOrigin.y(), &positionMatrix);

    auto [needsTransform, subRunDeviceBounds] =
            subrun->deviceRectAndNeedsTransform(positionMatrix);
    if (subRunDeviceBounds.isEmpty()) {
        return {nullptr, nullptr};
    }

    SkIRect geometricClipRect = SkIRect::MakeEmpty();
    if (!needsTransform) {
        const SkRect deviceBounds = SkRect::MakeWH(sdc->width(), sdc->height());
        RsPreClipSummary summary{};
        summary.has_clip = (clip != nullptr);
        if (clip != nullptr) {
            auto result = clip->preApply(subRunDeviceBounds, GrAA::kNo);
            switch (result.fEffect) {
                case GrClip::Effect::kClipped:
                    summary.effect = RsPreClipEffect::kClipped;
                    break;
                case GrClip::Effect::kUnclipped:
                    summary.effect = RsPreClipEffect::kUnclipped;
                    break;
                case GrClip::Effect::kClippedOut:
                    summary.effect = RsPreClipEffect::kClippedOut;
                    break;
            }
            summary.is_rect = result.fIsRRect && result.fRRect.isRect();
            summary.is_aa = (result.fAA == GrAA::kYes);
            if (summary.is_rect) {
                summary.rect = result.fRRect.rect();
            }
        }

        RsClipCalcResult clipRes;
        skia_rs_ganesh_atlas_text_op_calculate_clip(
                &summary, &deviceBounds, &subRunDeviceBounds, &clipRes);

        switch (clipRes.method) {
            case RsClipMethod::kClippedOut:
                return {nullptr, nullptr};
            case RsClipMethod::kUnclipped:
            case RsClipMethod::kGeometryClipped:
                clip = nullptr;
                break;
            case RsClipMethod::kGPUClipped:
                break;
        }
        geometricClipRect = clipRes.clip_rect;
        if (!geometricClipRect.isEmpty()) {
            SkASSERT(clip == nullptr);
        }
    }

    GrPaint grPaint;
    const SkPMColor4f drawingColor =
            calculate_colors(sdc, paint, viewMatrix, subrun->maskFormat(), &grPaint);

    auto geometry = AtlasTextOp::Geometry::Make(
            *subrun, viewMatrix, drawOrigin, geometricClipRect,
            std::move(subRunStorage), drawingColor, sdc->arenaAlloc());

    GrRecordingContext* const rContext = sdc->recordingContext();

    GrOp::Owner op;
#if !defined(SK_DISABLE_SDF_TEXT)
    auto glyphParams = subrun->glyphParams();
    if (glyphParams.isSDF) {
        SkMatrix viewDiff = subrun->vertexFiller().viewDifference(positionMatrix);
        RsSdfParameters sdf;
        skia_rs_ganesh_atlas_text_op_calculate_sdf_params(
                &viewDiff,
                static_cast<int32_t>(sdc->surfaceProps().pixelGeometry()),
                sdc->colorInfo().isLinearlyBlended(),
                glyphParams.isLCD,
                glyphParams.isAA,
                &sdf);
        op = GrOp::Make<AtlasTextOp>(rContext,
                                     static_cast<MaskType>(sdf.mask_type),
                                     true,
                                     subrun->glyphCount(),
                                     subRunDeviceBounds,
                                     SkPaintPriv::ComputeLuminanceColor(paint),
                                     sdf.use_gamma_correct_distance_table,
                                     sdf.dfgp_flags,
                                     geometry,
                                     std::move(grPaint));
    } else
#endif
    {
        MaskType mt = static_cast<MaskType>(skia_rs_ganesh_atlas_text_op_mask_type(
                static_cast<int32_t>(subrun->maskFormat())));
        op = GrOp::Make<AtlasTextOp>(rContext,
                                     mt,
                                     needsTransform,
                                     subrun->glyphCount(),
                                     subRunDeviceBounds,
                                     geometry,
                                     sdc->colorInfo(),
                                     std::move(grPaint));
    }

    return {clip, std::move(op)};
}

AtlasTextOp::AtlasTextOp(MaskType maskType,
                         bool needsTransform,
                         int glyphCount,
                         SkRect deviceRect,
                         Geometry* geo,
                         const GrColorInfo& dstColorInfo,
                         GrPaint&& paint)
        : INHERITED{ClassID()}
        , fProcessors(std::move(paint))
        , fNumGlyphs(glyphCount)
        , fDFGPFlags(0)
        , fMaskType(static_cast<uint32_t>(maskType))
        , fUsesLocalCoords(false)
        , fNeedsGlyphTransform(needsTransform)
        , fHasPerspective(needsTransform && geo->fDrawMatrix.hasPerspective())
        , fUseGammaCorrectDistanceTable(false)
        , fHead{geo}
        , fTail{&fHead->fNext} {
    this->setBounds(deviceRect, HasAABloat::kNo, IsHairline::kNo);
    if (maskType == MaskType::kColorBitmap) {
        fColorSpaceXform = dstColorInfo.refColorSpaceXformFromSRGB();
    }
}

AtlasTextOp::AtlasTextOp(MaskType maskType,
                         bool needsTransform,
                         int glyphCount,
                         SkRect deviceRect,
                         SkColor luminanceColor,
                         bool useGammaCorrectDistanceTable,
                         uint32_t DFGPFlags,
                         Geometry* geo,
                         GrPaint&& paint)
        : INHERITED{ClassID()}
        , fProcessors(std::move(paint))
        , fNumGlyphs(glyphCount)
        , fDFGPFlags(DFGPFlags)
        , fMaskType(static_cast<uint32_t>(maskType))
        , fUsesLocalCoords(false)
        , fNeedsGlyphTransform(needsTransform)
        , fHasPerspective(needsTransform && geo->fDrawMatrix.hasPerspective())
        , fUseGammaCorrectDistanceTable(useGammaCorrectDistanceTable)
        , fLuminanceColor(luminanceColor)
        , fHead{geo}
        , fTail{&fHead->fNext} {
    this->setBounds(deviceRect, HasAABloat::kNo, IsHairline::kNo);
}

auto AtlasTextOp::Geometry::Make(const sktext::gpu::AtlasSubRun& subRun,
                                 const SkMatrix& drawMatrix,
                                 SkPoint drawOrigin,
                                 SkIRect clipRect,
                                 sk_sp<SkRefCnt>&& supportData,
                                 const SkPMColor4f& color,
                                 SkArenaAlloc* alloc) -> Geometry* {
    void* geo = alloc->makeBytesAlignedTo(sizeof(Geometry), alignof(Geometry));
    return new (geo) Geometry{subRun,
                              drawMatrix,
                              drawOrigin,
                              clipRect,
                              std::move(supportData),
                              color};
}

void AtlasTextOp::Geometry::fillVertexData(void* dst, int offset, int count) const {
    SkASSERT(fSubRun.glyphVector().hasBackendData());
    auto& glyphData = fSubRun.glyphVector().accessBackendData<GlyphData>();
    auto glyphSpan = fSubRun.glyphVector().accessBackendGlyphs<Glyph>();

    SkMatrix positionMatrix;
    skia_rs_ganesh_atlas_text_op_position_matrix(
            &fDrawMatrix, fDrawOrigin.x(), fDrawOrigin.y(), &positionMatrix);

    glyphData.fillVertexData(fSubRun.vertexFiller(),
                             glyphSpan,
                             offset,
                             count,
                             fColor,
                             positionMatrix,
                             fClipRect,
                             dst);
}

void AtlasTextOp::visitProxies(const GrVisitProxyFunc& func) const {
    fProcessors.visitProxies(func);
}

#if defined(GPU_TEST_UTILS)
SkString AtlasTextOp::onDumpInfo() const {
    SkString str;
    int i = 0;
    for (Geometry* geom = fHead; geom != nullptr; geom = geom->fNext) {
        str.appendf("%d: Color: 0x%08x Trans: %.2f,%.2f\n",
                    i++,
                    geom->fColor.toBytes_RGBA(),
                    geom->fDrawOrigin.x(),
                    geom->fDrawOrigin.y());
    }
    str += fProcessors.dumpProcessors();
    return str;
}
#endif

GrDrawOp::FixedFunctionFlags AtlasTextOp::fixedFunctionFlags() const {
    return FixedFunctionFlags::kNone;
}

GrProcessorSet::Analysis AtlasTextOp::finalize(const GrCaps& caps,
                                               const GrAppliedClip* clip,
                                               GrClampType clampType) {
    RsFinalizeSetup setup;
    skia_rs_ganesh_atlas_text_op_finalize_setup(fMaskType, &setup);

    GrProcessorAnalysisColor color;
    if (setup.color_is_unknown) {
        color.setToUnknown();
    } else {
        color.setToConstant(fHead->fColor);
    }

    GrProcessorAnalysisCoverage coverage;
    switch (setup.coverage) {
        case RsProcessorCoverageKind::kSingleChannel:
            coverage = GrProcessorAnalysisCoverage::kSingleChannel;
            break;
        case RsProcessorCoverageKind::kLCD:
            coverage = GrProcessorAnalysisCoverage::kLCD;
            break;
        case RsProcessorCoverageKind::kNone:
        default:
            coverage = GrProcessorAnalysisCoverage::kNone;
            break;
    }

    auto analysis = fProcessors.finalize(color, coverage, clip, &GrUserStencilSettings::kUnused,
                                         caps, clampType, &fHead->fColor);
    fUsesLocalCoords = analysis.usesLocalCoords();
    return analysis;
}

bool AtlasTextOp::onPrepareDraws(GrMeshDrawTarget* target) {
    auto resourceProvider = target->resourceProvider();

    SkMatrix localMatrix = SkMatrix::I();
    if (fUsesLocalCoords && !fHead->fDrawMatrix.invert(&localMatrix)) {
        return true;
    }

    GrAtlasManager* atlasManager = target->atlasManager();
    MaskFormat maskFormat = this->maskFormat();

    unsigned int numActiveViews;
    const GrSurfaceProxyView* views = atlasManager->getViews(maskFormat, &numActiveViews);
    if (!views) {
        SKIA_LOG_E("Could not allocate backing texture for atlas");
        return false;
    }
    SkASSERT(views[0].proxy());

    static constexpr int kMaxTextures = GrBitmapTextGeoProc::kMaxTextures;
#if !defined(SK_DISABLE_SDF_TEXT)
    static_assert(GrDistanceFieldA8TextGeoProc::kMaxTextures == kMaxTextures);
    static_assert(GrDistanceFieldLCDTextGeoProc::kMaxTextures == kMaxTextures);
#endif

    auto primProcProxies = target->allocPrimProcProxyPtrs(kMaxTextures);
    for (unsigned i = 0; i < numActiveViews; ++i) {
        primProcProxies[i] = views[i].proxy();
        target->sampledProxyArray()->push_back(views[i].proxy());
    }

    FlushInfo flushInfo;
    flushInfo.fPrimProcProxies = primProcProxies;
    flushInfo.fIndexBuffer = resourceProvider->refNonAAQuadIndexBuffer();
    if (!flushInfo.fIndexBuffer) SK_UNLIKELY {
        SKIA_LOG_E("Could not allocate index buffer");
        return false;
    }

#if !defined(SK_DISABLE_SDF_TEXT)
    if (this->usesDistanceFields()) {
        flushInfo.fGeometryProcessor = this->setupDfProcessor(
                target->allocator(), *target->caps().shaderCaps(),
                localMatrix, views, numActiveViews);
    } else
#endif
    {
        bool useLinear = skia_rs_ganesh_atlas_text_op_use_linear_filter(
                fNeedsGlyphTransform, atlasManager->supportsBilerp(),
                fHead->fSubRun.glyphSrcPadding());
        auto filter = useLinear ? GrSamplerState::Filter::kLinear
                                : GrSamplerState::Filter::kNearest;
        flushInfo.fGeometryProcessor = GrBitmapTextGeoProc::Make(
                target->allocator(), *target->caps().shaderCaps(), fHead->fColor,
                /*wideColor=*/false, fColorSpaceXform, views, numActiveViews, filter,
                maskFormat, localMatrix, fHasPerspective);
    }

    const int vertexStride = static_cast<int>(flushInfo.fGeometryProcessor->vertexStride());
    RsVertexBatchLimits limits;
    skia_rs_ganesh_atlas_text_op_batch_limits(
            vertexStride, static_cast<int32_t>(GrBufferAllocPool::kDefaultBufferSize), &limits);
    const int quadSize = limits.quad_size;
    const int maxQuadsPerBuffer = limits.max_quads_per_buffer;

    int allGlyphsCursor = 0;
    const int allGlyphsEnd = fNumGlyphs;
    int quadCursor;
    int quadEnd;
    char* vertices;

    auto resetVertexBuffer = [&] {
        quadCursor = 0;
        quadEnd = std::min(maxQuadsPerBuffer, allGlyphsEnd - allGlyphsCursor);

        vertices = static_cast<char*>(target->makeVertexSpace(
                vertexStride, kVerticesPerGlyph * quadEnd,
                &flushInfo.fVertexBuffer, &flushInfo.fVertexOffset));
        if (!vertices || !flushInfo.fVertexBuffer) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }
        return true;
    };

    if (!resetVertexBuffer()) {
        return false;
    }

    for (const Geometry* geo = fHead; geo != nullptr; geo = geo->fNext) {
        const sktext::gpu::AtlasSubRun& subRun = geo->fSubRun;

        if (!subRun.glyphVector().hasBackendData()) {
            subRun.glyphVector().initBackendData<GlyphData>(
                    target->strikeCache(), atlasManager, maskFormat,
                    subRun.glyphSrcPadding(), this->usesDistanceFields());
        }

        auto& glyphData = subRun.glyphVector().accessBackendData<GlyphData>();
        int strideCheck = SkToInt(glyphData.vertexStride(subRun.maskFormat(), geo->fDrawMatrix));
        SkASSERTF_RELEASE(strideCheck == vertexStride, "stride mismatch");

        const int subRunEnd = subRun.glyphCount();
        for (int subRunCursor = 0; subRunCursor < subRunEnd;) {
            int regenEnd = subRunCursor + std::min(subRunEnd - subRunCursor, quadEnd - quadCursor);
            auto [ok, glyphsRegenerated] = glyphData.regenerateAtlas(
                    subRunCursor, regenEnd, subRun.glyphVector(), target);
            if (!ok) {
                return false;
            }

            geo->fillVertexData(vertices + quadCursor * quadSize, subRunCursor, glyphsRegenerated);

            subRunCursor += glyphsRegenerated;
            quadCursor += glyphsRegenerated;
            allGlyphsCursor += glyphsRegenerated;
            flushInfo.fGlyphsToFlush += glyphsRegenerated;

            if (quadCursor == quadEnd || subRunCursor < subRunEnd) {
                if (subRunCursor < subRunEnd) {
                    ATRACE_ANDROID_FRAMEWORK_ALWAYS("Atlas full");
                }
                this->createDrawForGeneratedGlyphs(target, &flushInfo);
                if (quadCursor == quadEnd && allGlyphsCursor < allGlyphsEnd) {
                    if (!resetVertexBuffer()) {
                        return false;
                    }
                }
            }
        }
    }
    return true;
}

bool AtlasTextOp::onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) {
    auto pipeline = GrSimpleMeshDrawOpHelper::CreatePipeline(
            flushState, std::move(fProcessors), GrPipeline::InputFlags::kNone);
    return flushState->executeDrawsAndUploadsForMeshDrawOp(
            this, chainBounds, pipeline, &GrUserStencilSettings::kUnused);
}

void AtlasTextOp::createDrawForGeneratedGlyphs(GrMeshDrawTarget* target,
                                               FlushInfo* flushInfo) const {
    if (!flushInfo->fGlyphsToFlush) {
        return;
    }

    auto atlasManager = target->atlasManager();
    GrGeometryProcessor* gp = flushInfo->fGeometryProcessor;
    MaskFormat maskFormat = this->maskFormat();

    unsigned int numActiveViews;
    const GrSurfaceProxyView* views = atlasManager->getViews(maskFormat, &numActiveViews);
    SkASSERT(views);
    if (!views || 0 == numActiveViews) {
        return;
    }
    if (gp->numTextureSamplers() != static_cast<int>(numActiveViews)) {
        for (unsigned i = gp->numTextureSamplers(); i < numActiveViews; ++i) {
            flushInfo->fPrimProcProxies[i] = views[i].proxy();
            target->sampledProxyArray()->push_back(views[i].proxy());
            for (int d = 0; d < flushInfo->fNumDraws; ++d) {
                flushInfo->fPrimProcProxies[i]->ref();
            }
        }
#if !defined(SK_DISABLE_SDF_TEXT)
        if (this->usesDistanceFields()) {
            if (this->isLCD()) {
                reinterpret_cast<GrDistanceFieldLCDTextGeoProc*>(gp)->addNewViews(
                        views, numActiveViews, GrSamplerState::Filter::kLinear);
            } else {
                reinterpret_cast<GrDistanceFieldA8TextGeoProc*>(gp)->addNewViews(
                        views, numActiveViews, GrSamplerState::Filter::kLinear);
            }
        } else
#endif
        {
            bool useLinear = skia_rs_ganesh_atlas_text_op_use_linear_filter(
                    fNeedsGlyphTransform, /*atlas_supports_bilerp=*/false,
                    fHead->fSubRun.glyphSrcPadding());
            auto filter = useLinear ? GrSamplerState::Filter::kLinear
                                    : GrSamplerState::Filter::kNearest;
            reinterpret_cast<GrBitmapTextGeoProc*>(gp)->addNewViews(views, numActiveViews, filter);
        }
    }

    int maxGlyphsPerDraw =
            skia_rs_ganesh_atlas_text_op_max_glyphs_per_draw(flushInfo->fIndexBuffer->size());
    GrSimpleMesh* mesh = target->allocMesh();
    mesh->setIndexedPatterned(flushInfo->fIndexBuffer, kIndicesPerGlyph, flushInfo->fGlyphsToFlush,
                              maxGlyphsPerDraw, flushInfo->fVertexBuffer, kVerticesPerGlyph,
                              flushInfo->fVertexOffset);
    target->recordDraw(flushInfo->fGeometryProcessor, mesh, 1, flushInfo->fPrimProcProxies,
                       GrPrimitiveType::kTriangles);
    flushInfo->fVertexOffset += kVerticesPerGlyph * flushInfo->fGlyphsToFlush;
    flushInfo->fGlyphsToFlush = 0;
    ++flushInfo->fNumDraws;
}

GrOp::CombineResult AtlasTextOp::onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) {
    (void)caps;
    auto that = t->cast<AtlasTextOp>();

    RsCombineCheckInput input{
            fDFGPFlags,
            that->fDFGPFlags,
            fMaskType,
            that->fMaskType,
            static_cast<bool>(fUsesLocalCoords),
            static_cast<bool>(that->fUsesLocalCoords),
            static_cast<bool>(fNeedsGlyphTransform),
            static_cast<bool>(that->fNeedsGlyphTransform),
            static_cast<bool>(fHasPerspective),
            static_cast<bool>(that->fHasPerspective),
            static_cast<bool>(fUseGammaCorrectDistanceTable),
            static_cast<bool>(that->fUseGammaCorrectDistanceTable),
            fHead->fSubRun.glyphSrcPadding(),
            that->fHead->fSubRun.glyphSrcPadding(),
            (fProcessors == that->fProcessors),
            fHead->fDrawMatrix,
            that->fHead->fDrawMatrix,
            fLuminanceColor,
            that->fLuminanceColor,
            {fHead->fColor.fR, fHead->fColor.fG, fHead->fColor.fB, fHead->fColor.fA},
            {that->fHead->fColor.fR, that->fHead->fColor.fG, that->fHead->fColor.fB,
             that->fHead->fColor.fA},
            fNumGlyphs,
            that->fNumGlyphs,
    };

    if (!skia_rs_ganesh_atlas_text_op_can_combine(&input)) {
        return CombineResult::kCannotCombine;
    }

    fNumGlyphs += that->fNumGlyphs;
    this->addGeometry(that->fHead);
    that->fHead = nullptr;
    return CombineResult::kMerged;
}

#if !defined(SK_DISABLE_SDF_TEXT)
GrGeometryProcessor* AtlasTextOp::setupDfProcessor(SkArenaAlloc* arena,
                                                   const GrShaderCaps& caps,
                                                   const SkMatrix& localMatrix,
                                                   const GrSurfaceProxyView* views,
                                                   unsigned int numActiveViews) const {
    auto dfAdjustTable = sktext::gpu::DistanceFieldAdjustTable::Get();

    if (this->isLCD()) {
        float redCorrection = dfAdjustTable->getAdjustment(
                SkColorGetR(fLuminanceColor), fUseGammaCorrectDistanceTable);
        float greenCorrection = dfAdjustTable->getAdjustment(
                SkColorGetG(fLuminanceColor), fUseGammaCorrectDistanceTable);
        float blueCorrection = dfAdjustTable->getAdjustment(
                SkColorGetB(fLuminanceColor), fUseGammaCorrectDistanceTable);
        GrDistanceFieldLCDTextGeoProc::DistanceAdjust widthAdjust =
                GrDistanceFieldLCDTextGeoProc::DistanceAdjust::Make(
                        redCorrection, greenCorrection, blueCorrection);
        return GrDistanceFieldLCDTextGeoProc::Make(
                arena, caps, views, numActiveViews, GrSamplerState::Filter::kLinear,
                widthAdjust, fDFGPFlags, localMatrix);
    } else {
#if defined(SK_GAMMA_APPLY_TO_A8)
        float correction = 0;
        if (this->maskType() != MaskType::kAliasedDistanceField) {
            U8CPU lum = SkColorSpaceLuminance::computeLuminance(SK_GAMMA_EXPONENT, fLuminanceColor);
            correction = dfAdjustTable->getAdjustment(lum, fUseGammaCorrectDistanceTable);
        }
        return GrDistanceFieldA8TextGeoProc::Make(
                arena, caps, views, numActiveViews, GrSamplerState::Filter::kLinear,
                correction, fDFGPFlags, localMatrix);
#else
        return GrDistanceFieldA8TextGeoProc::Make(
                arena, caps, views, numActiveViews, GrSamplerState::Filter::kLinear,
                fDFGPFlags, localMatrix);
#endif
    }
}
#endif

// ============================================================================
// 6. text/GlyphData.cpp
// ============================================================================

GlyphData::GlyphData(sk_sp<TextStrike> strike,
                     GrAtlasManager* atlasMgr,
                     MaskFormat maskFormat,
                     int srcPadding,
                     bool isSDF)
        : fTextStrike{std::move(strike)}
        , fIsSDF(isSDF) {
    std::tie(fResolvedMaskFormat, fSrcPadding) =
            atlasMgr->resolveFormatAndPadding(maskFormat, srcPadding);
}

GlyphData::~GlyphData() = default;

Glyph GlyphData::makeGlyphFromID(SkPackedGlyphID id) {
    sktext::gpu::PackedGPUGlyphID gpuID{id, fResolvedMaskFormat, fSrcPadding, fIsSDF};
    return Glyph{fTextStrike->getGlyph(gpuID)};
}

std::tuple<bool, int> GlyphData::regenerateAtlas(int begin,
                                                 int end,
                                                 sktext::gpu::GlyphVector& glyphVector,
                                                 GrMeshDrawTarget* target) {
    SkASSERT(glyphVector.hasBackendData());
    SkASSERT(0 <= begin && begin < end && end <= glyphVector.glyphCount());
    GrAtlasManager* atlasManager = target->atlasManager();
    GrDeferredUploadTarget* uploadTarget = target->deferredUploadTarget();

    uint64_t currentAtlasGen = atlasManager->atlasGeneration(fResolvedMaskFormat);

    if (fAtlasGeneration != currentAtlasGen) {
        SkSpan<const Glyph> glyphSpan = glyphVector.accessBackendGlyphs<Glyph>();
        fBulkUseUpdater.reset();

        SkBulkGlyphMetricsAndImages metricsAndImages{fTextStrike->strikeSpec()};
        auto tokenTracker = uploadTarget->tokenTracker();
        int glyphsPlacedInAtlas = 0;
        bool success = true;
        for (int i = begin; i < end; i++) {
            const Glyph& glyph = glyphSpan[i];
            SkASSERT(glyph.entry().fKey.maskFormat() == fResolvedMaskFormat);
            SkASSERT(glyph.entry().fKey.padding() == fSrcPadding);
            SkASSERT(glyph.entry().fKey.isSDF() == fIsSDF);
            if (!atlasManager->hasGlyph(glyph.entry())) {
                const SkGlyph& skGlyph = *metricsAndImages.glyph(glyph.packedID());
                auto code = atlasManager->addGlyphToAtlas(
                        skGlyph, &glyph.entry(), target->resourceProvider(), uploadTarget);
                if (code != GrDrawOpAtlas::ErrorCode::kSucceeded) {
                    success = code != GrDrawOpAtlas::ErrorCode::kError;
                    break;
                }
            }
            atlasManager->addGlyphToBulkAndSetUseToken(
                    &fBulkUseUpdater, glyph.entry(), tokenTracker->nextDrawToken());
            glyphsPlacedInAtlas++;
        }

        if (skia_rs_ganesh_atlas_glyph_data_should_update_gen(
                    success, begin, glyphsPlacedInAtlas, glyphVector.glyphCount())) {
            fAtlasGeneration = atlasManager->atlasGeneration(fResolvedMaskFormat);
        }

        return {success, glyphsPlacedInAtlas};
    } else {
        atlasManager->setUseTokenBulk(
                fBulkUseUpdater, uploadTarget->tokenTracker()->nextDrawToken(),
                fResolvedMaskFormat);
        return {true, end - begin};
    }
}

size_t GlyphData::vertexStride(MaskFormat mf, const SkMatrix& matrix) const {
    return skia_rs_ganesh_atlas_glyph_data_vertex_stride(
            static_cast<int32_t>(mf), matrix.hasPerspective());
}

void GlyphData::fillVertexData(const sktext::gpu::VertexFiller& vf,
                               SkSpan<const Glyph> glyphs,
                               int offset,
                               int count,
                               const SkPMColor4f& pmColor,
                               const SkMatrix& positionMatrix,
                               SkIRect clip,
                               void* vertexBuffer) {
    if (count <= 0) {
        return;
    }

    GrColor color = pmColor.toBytes_RGBA();
    const SkSpan<const Glyph> glyphSub = glyphs.subspan(offset, count);
    const SkSpan<const SkPoint> topLeftSub = vf.topLefts().subspan(offset, count);
    const int32_t mf = static_cast<int32_t>(vf.maskFormat());

    // Gather glyph UV quads into a contiguous stack/small-vector buffer for Rust FFI.
    skia_private::AutoSTArray<64, std::array<uint16_t, 4>> uvsStorage(count);
    for (int i = 0; i < count; ++i) {
        uvsStorage[i] = glyphSub[i].entry().fAtlasLocator.getUVs();
    }
    const auto* uvsPtr = reinterpret_cast<const uint16_t (*)[4]>(uvsStorage.get());

    if (vf.canDrawDirect()) {
        auto [noTransformNeeded, originOffset] = vf.canUseDirect(positionMatrix);
        if (noTransformNeeded) {
            size_t stride = this->vertexStride(vf.maskFormat(), SkMatrix::I());
            size_t outLen = static_cast<size_t>(count) * 4 * stride;
            skia_rs_ganesh_atlas_glyph_data_fill_direct(
                    uvsPtr, topLeftSub.data(), static_cast<size_t>(count),
                    mf, color, originOffset.x(), originOffset.y(),
                    !clip.isEmpty(), &clip,
                    reinterpret_cast<uint8_t*>(vertexBuffer), outLen);
            return;
        }
    }

    SkMatrix viewDifference = vf.viewDifference(positionMatrix);
    size_t stride = this->vertexStride(vf.maskFormat(), positionMatrix);
    size_t outLen = static_cast<size_t>(count) * 4 * stride;
    if (!positionMatrix.hasPerspective()) {
        skia_rs_ganesh_atlas_glyph_data_fill_2d(
                uvsPtr, topLeftSub.data(), static_cast<size_t>(count),
                mf, color, &viewDifference,
                reinterpret_cast<uint8_t*>(vertexBuffer), outLen);
    } else {
        skia_rs_ganesh_atlas_glyph_data_fill_3d(
                uvsPtr, topLeftSub.data(), static_cast<size_t>(count),
                mf, color, &viewDifference,
                reinterpret_cast<uint8_t*>(vertexBuffer), outLen);
    }
}

// ============================================================================
// 8. text/TextStrike.cpp
// ============================================================================

TextStrike::TextStrike(sktext::gpu::StrikeCache* strikeCache, const SkStrikeSpec& strikeSpec)
        : TextStrikeBase(strikeCache, strikeSpec) {}

sk_sp<TextStrike> TextStrike::GetOrCreate(sktext::gpu::StrikeCache* strikeCache,
                                          const SkStrikeSpec& strikeSpec) {
    auto existingStrike = Find(strikeCache, strikeSpec.descriptor());
    if (existingStrike) {
        return sk_ref_sp(static_cast<TextStrike*>(existingStrike.get()));
    }

    auto newStrike = sk_make_sp<TextStrike>(strikeCache, strikeSpec);
    Add(strikeCache, newStrike);
    return newStrike;
}

GlyphEntry* TextStrike::getGlyph(PackedGPUGlyphID packedGlyphID) {
    GlyphEntry* glyph = fCache.findOrNull(packedGlyphID);
    if (glyph == nullptr) {
        glyph = fAlloc.make<GlyphEntry>(packedGlyphID);
        fCache.set(glyph);
        this->addMemoryUsed(sizeof(GlyphEntry));
    }
    return glyph;
}

const sktext::gpu::PackedGPUGlyphID& TextStrike::HashTraits::GetKey(const GlyphEntry* glyph) {
    return glyph->fKey;
}

uint32_t TextStrike::HashTraits::Hash(PackedGPUGlyphID key) {
    // PackedGPUGlyphID stores a single uint32_t fID; copy bits cleanly via memcpy.
    static_assert(sizeof(PackedGPUGlyphID) == sizeof(uint32_t));
    uint32_t raw = 0;
    std::memcpy(&raw, &key, sizeof(raw));
    return skia_rs_ganesh_atlas_text_strike_hash_key(raw);
}

}  // namespace skgpu::ganesh

// ============================================================================
// 7. text/GrAtlasManager.cpp
// ============================================================================

GrAtlasManager::GrAtlasManager(GrProxyProvider* proxyProvider,
                               size_t maxTextureBytes,
                               GrDrawOpAtlas::AllowMultitexturing allowMultitexturing,
                               bool supportBilerpAtlas)
        : fAllowMultitexturing{allowMultitexturing}
        , fSupportBilerpAtlas{supportBilerpAtlas}
        , fProxyProvider{proxyProvider}
        , fCaps{fProxyProvider->refCaps()}
        , fAtlasConfig{fCaps->maxTextureSize(), maxTextureBytes} {}

GrAtlasManager::~GrAtlasManager() = default;

void GrAtlasManager::freeAll() {
    for (int i = 0; i < skgpu::kMaskFormatCount; ++i) {
        fAtlases[i] = nullptr;
    }
}

bool GrAtlasManager::hasGlyph(const skgpu::ganesh::GlyphEntry& glyph) {
    return this->getAtlas(glyph.fKey.maskFormat())->hasID(glyph.fAtlasLocator.plotLocator());
}

GrDrawOpAtlas::ErrorCode GrAtlasManager::addGlyphToAtlas(
        const SkGlyph& skGlyph,
        skgpu::ganesh::GlyphEntry* glyph,
        GrResourceProvider* resourceProvider,
        GrDeferredUploadTarget* uploadTarget) {
    if (skGlyph.image() == nullptr) {
        return GrDrawOpAtlas::ErrorCode::kError;
    }
    SkASSERT(glyph != nullptr);

    const int srcPadding = glyph->fKey.padding();
#if !defined(SK_DISABLE_SDF_TEXT)
    SkDEBUGCODE(const bool skGlyphIsSDF = skGlyph.maskFormat() == SkMask::Format::kSDF_Format;)
    SkASSERT(0 <= srcPadding && srcPadding <= SK_DistanceFieldInset);
    SkASSERT(skGlyphIsSDF == glyph->fKey.isSDF());
#else
    SkASSERT(0 <= srcPadding);
    SkASSERT(!glyph->fKey.isSDF());
#endif

    const skgpu::MaskFormat expectedMaskFormat = glyph->fKey.maskFormat();
    SkASSERT(expectedMaskFormat == this->resolveMaskFormat(glyph->fKey.maskFormat()));
    SkASSERT(srcPadding != 0 || !fSupportBilerpAtlas);

    RsGlyphPackPlan plan;
    skia_rs_ganesh_atlas_manager_plan_glyph_pack(
            skGlyph.width(), skGlyph.height(), srcPadding, glyph->fKey.isSDF(),
            static_cast<int32_t>(expectedMaskFormat), &plan);

    if (!plan.valid) {
        // Invalid srcPadding fails cleanly; corrupted empty glyph hits release assert like upstream.
        if (srcPadding == 0 || srcPadding == 1
#if !defined(SK_DISABLE_SDF_TEXT)
            || srcPadding == SK_DistanceFieldInset
#endif
        ) {
            SkASSERT_RELEASE(plan.width > 2 * srcPadding && plan.height > 2 * srcPadding);
        }
        return GrDrawOpAtlas::ErrorCode::kError;
    }

    SkAutoSMalloc<1024> storage(plan.total_bytes);
    size_t srcBytes = static_cast<size_t>(skGlyph.height()) * static_cast<size_t>(skGlyph.rowBytes());
    constexpr bool kBGRAIsNative = kN32_SkColorType == kBGRA_8888_SkColorType;

    bool packed = skia_rs_ganesh_atlas_manager_pack_padded_glyph(
            reinterpret_cast<const uint8_t*>(skGlyph.image()),
            srcBytes,
            skGlyph.width(),
            skGlyph.height(),
            static_cast<size_t>(skGlyph.rowBytes()),
            static_cast<uint8_t>(skGlyph.maskFormat()),
            static_cast<int32_t>(expectedMaskFormat),
            &plan,
            reinterpret_cast<uint8_t*>(storage.get()),
            plan.total_bytes,
            kBGRAIsNative);
    if (!packed) {
        return GrDrawOpAtlas::ErrorCode::kError;
    }

    auto errorCode = this->addToAtlas(
            resourceProvider, uploadTarget, expectedMaskFormat,
            plan.width, plan.height, storage.get(), &glyph->fAtlasLocator);
    if (errorCode == GrDrawOpAtlas::ErrorCode::kSucceeded) {
        glyph->fAtlasLocator.insetSrc(srcPadding);
    }

    return errorCode;
}

void GrAtlasManager::addGlyphToBulkAndSetUseToken(GrBulkUsePlotUpdater* updater,
                                                  const skgpu::ganesh::GlyphEntry& glyph,
                                                  skgpu::Token token) {
    if (updater->add(glyph.fAtlasLocator)) {
        this->getAtlas(glyph.fKey.maskFormat())->setLastUseToken(glyph.fAtlasLocator, token);
    }
}

bool GrAtlasManager::initAtlas(skgpu::MaskFormat format) {
    int index = MaskFormatToAtlasIndex(format);
    if (fAtlases[index] == nullptr) {
        SkColorType colorType = MaskFormatToColorType(format);
        GrColorType grColorType = SkColorTypeToGrColorType(colorType);
        SkISize atlasDimensions = fAtlasConfig.atlasDimensions(format);
        SkISize plotDimensions = fAtlasConfig.plotDimensions(format);

        const GrBackendFormat backendFormat =
                fCaps->getDefaultBackendFormat(grColorType, GrRenderable::kNo);

        fAtlases[index] = GrDrawOpAtlas::Make(
                fProxyProvider, backendFormat,
                GrColorTypeToSkColorType(grColorType),
                GrColorTypeBytesPerPixel(grColorType),
                atlasDimensions.width(), atlasDimensions.height(),
                plotDimensions.width(), plotDimensions.height(),
                this,
                fAllowMultitexturing,
                nullptr,
                /*label=*/"TextAtlas");
        if (!fAtlases[index]) {
            return false;
        }
    }
    return true;
}
