/*
 * Safe Rust bridge for Phase 4A.2 `skia-rs-gpu-text` (SubRun, Slug, TextBlob):
 *   src/text/gpu/SubRunContainer.cpp
 *   src/text/gpu/Slug.cpp
 *   src/text/gpu/SlugImpl.cpp
 *   src/text/gpu/TextBlob.cpp
 *   src/text/gpu/TextBlobRedrawCoordinator.cpp
 * (GN target :gpu_shared)
 */
#include "include/core/SkCanvas.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkFont.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSerialProcs.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkCPUTypes.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTLogic.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/Slug.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDevice.h"
#include "src/core/SkDistanceFieldGen.h"
#include "src/core/SkEnumerate.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkPaintPriv.h"
#include "src/core/SkPathEffectBase.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkStrike.h"
#include "src/core/SkStrikeCache.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkWriteBuffer.h"
#include "src/core/SkZip.h"
#include "src/gpu/MaskFormat.h"
#include "src/text/GlyphRun.h"
#include "src/text/StrikeForGPU.h"
#include "src/text/gpu/GlyphUtils.h"
#include "src/text/gpu/SDFMaskFilter.h"
#include "src/text/gpu/SlugImpl.h"
#include "src/text/gpu/StrikeCache.h"
#include "src/text/gpu/SubRunAllocator.h"
#include "src/text/gpu/SubRunContainer.h"
#include "src/text/gpu/SubRunControl.h"
#include "src/text/gpu/TextBlob.h"
#include "src/text/gpu/TextBlobRedrawCoordinator.h"
#include "src/rust_bridge/gen/skia_rs_gpu_text.h"
#include "src/text/gpu/VertexFiller.h"
#include <algorithm>
#include <array>
#include <climits>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <memory>
#include <new>
#include <optional>
#include <tuple>
#include <utility>
#include <vector>
class SkData;
class SkStrikeClient;
using namespace skia_private;
using namespace skglyph;
using MaskFormat = skgpu::MaskFormat;

// Must be outside namespace sktext::gpu for SkMessageBus declaration
DECLARE_SKMESSAGEBUS_MESSAGE(sktext::gpu::TextBlobRedrawCoordinator::PurgeBlobMessage, uint32_t, true)
namespace {
static_assert(sizeof(SkMatrix) == sizeof(Matrix) && sizeof(SkRect) == sizeof(Rect) &&
              sizeof(SkPoint) == sizeof(SkiaRsPoint) && sizeof(SkIPoint) == sizeof(IPoint));
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
#define SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
inline const Matrix* rs_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline Matrix* rs_mat(SkMatrix* m) { return reinterpret_cast<Matrix*>(m); }
#ifndef SKIA_RS_U_SkMatrix_anonymous_sk_mat_const_Matrix_0d7942
#define SKIA_RS_U_SkMatrix_anonymous_sk_mat_const_Matrix_0d7942
inline SkMatrix sk_mat(const Matrix& m) {
    SkMatrix out;
    std::memcpy(static_cast<void*>(&out), &m, sizeof(SkMatrix));
    return out;
}
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_pt_SkPoint_fd0782
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_pt_SkPoint_fd0782
inline SkiaRsPoint rs_pt(SkPoint p) { return {p.fX, p.fY}; }
#endif
inline SkPoint sk_pt(SkiaRsPoint p) { return {p.x, p.y}; }
#ifndef SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_2e79d8
#define SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_2e79d8
inline Rect rs_rect(SkRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
inline FfiGlyphRect to_rs_glyph_rect(SkGlyphRect g) {
    SkRect r = g.rect();
    return FfiGlyphRect{{-r.fLeft, -r.fTop, r.fRight, r.fBottom}};
}
inline SkRect rs_glyph_rect_to_skrect(FfiGlyphRect g) {
    return SkRect::MakeLTRB(-g.data[0], -g.data[1], g.data[2], g.data[3]);
}
inline FfiGlyphRect empty_rs_glyph_rect() {
    constexpr float kMax = std::numeric_limits<float>::max();
    return FfiGlyphRect{{-kMax, -kMax, -kMax, -kMax}};
}
inline FfiTextBlobKey to_rs_text_blob_key(const sktext::gpu::TextBlob::Key& k) {
    FfiTextBlobKey out{};
    out.unique_id = k.fUniqueID;
    out.canonical_color = k.fCanonicalColor;
    out.frame_width = k.fFrameWidth;
    out.miter_limit = k.fMiterLimit;
    out.pixel_geometry = static_cast<uint32_t>(k.fPixelGeometry);
    out.blur_sigma = k.fBlurRec.fSigma;
    out.blur_style = static_cast<int32_t>(k.fBlurRec.fStyle);
    out.scaler_context_flags = k.fScalerContextFlags;
    std::memcpy(&out.position_matrix, &k.fPositionMatrix, sizeof(Matrix));
    out.has_some_direct_subruns = k.fHasSomeDirectSubRuns;
    out.has_blur = k.fHasBlur;
    out.style = static_cast<uint8_t>(k.fStyle);
    out.join = static_cast<uint8_t>(k.fJoin);
    return out;
}
}  // namespace

// SubRunContainer.cpp
namespace sktext::gpu {
enum SubRun::SubRunStreamTag : int {
    kBad = 0, kDirectMaskStreamTag,
#if !defined(SK_DISABLE_SDF_TEXT)
    kSDFTStreamTag,
#endif
    kTransformMaskStreamTag, kPathStreamTag, kDrawableStreamTag, kSubRunStreamTagCount,
};
}  // namespace sktext::gpu

using namespace sktext;
using namespace sktext::gpu;

namespace {
SkSpan<const SkPackedGlyphID> get_packedIDs(SkZip<const SkPackedGlyphID, const SkPoint> accepted) {
    return accepted.get<0>();
}

SkSpan<const SkGlyphID> get_glyphIDs(SkZip<const SkGlyphID, const SkPoint> accepted) { return accepted.get<0>(); }
template <typename U>
SkSpan<const SkPoint> get_positions(SkZip<U, const SkPoint> accepted) { return accepted.template get<1>(); }
SkSpan<SkPoint> make_points_from_buffer(SkReadBuffer& buffer, SubRunAllocator* alloc) {
    uint32_t glyphCount = buffer.getArrayCount();
    if (!buffer.validate(skia_rs_gpu_text_validate_points_count(glyphCount))) {
        return {};
    }
    SkPoint* positionsData = alloc->makePODArray<SkPoint>(glyphCount);
    SkSpan<SkPoint> positions{positionsData, glyphCount};
    if (!buffer.readPointArray(positions)) {
        return {};
    }
    if (!buffer.validate(skia_rs_gpu_text_validate_glyph_positions(
                reinterpret_cast<const SkiaRsPoint*>(positions.data()), positions.size()))) {
        return {};
    }
    return positions;
}

std::optional<SkRect> reconstruct_safe_bounds(SkSpan<const SkPoint> leftTop, GlyphVector* glyphVector,
                                              skglyph::ActionType actionType, int inset) {
    const size_t count = leftTop.size();
    StrikeForGPU* strike = glyphVector->strikePromise().strike();
    StrikeMutationMonitor m{strike};
    STArray<64, FfiGlyphRect> digestBounds;
    digestBounds.resize(SkToInt(count));
    for (size_t i = 0; i < count; ++i) {
        SkPackedGlyphID packedID = glyphVector->getPackedGlyphID(SkToInt(i));
        SkGlyphDigest digest = strike->digestFor(actionType, packedID);
        digestBounds[SkToInt(i)] = to_rs_glyph_rect(digest.bounds());
    }
    SkRect outRect;
    if (!skia_rs_gpu_text_reconstruct_safe_bounds(
                reinterpret_cast<const SkiaRsPoint*>(leftTop.data()), digestBounds.data(),
                count, inset, reinterpret_cast<Rect*>(&outRect))) { return std::nullopt; }
    return outRect;
}

void flatten_vertex_filler(SkWriteBuffer& buffer, const VertexFiller& vf) {
    buffer.writeInt(static_cast<int>(vf.maskFormat()));
    buffer.writeBool(vf.canDrawDirect());
    buffer.writeMatrix(vf.creationMatrix());
    buffer.writePointArray(vf.topLefts());
}

std::optional<VertexFiller> make_vertex_filler_from_buffer(SkReadBuffer& buffer, SubRunAllocator* alloc,
                                                           GlyphVector* glyphVector, skglyph::ActionType actionType,
                                                           int inset) {
    MaskFormat maskFormat = buffer.read32LE(MaskFormat::kLast);
    const bool canDrawDirect = buffer.readBool();
    SkMatrix creationMatrix;
    buffer.readMatrix(&creationMatrix);
    if (!buffer.validate(skia_rs_gpu_text_validate_vf_header(static_cast<int32_t>(maskFormat), canDrawDirect,
                static_cast<uint8_t>(actionType), rs_mat(&creationMatrix)))) { return std::nullopt; }
    SkSpan<SkPoint> leftTop = make_points_from_buffer(buffer, alloc);
    if (leftTop.empty()) { return std::nullopt; }
    if (!buffer.validate(glyphVector->glyphCount() == (int)leftTop.size())) { return std::nullopt; }
    if (canDrawDirect && !buffer.validate(skia_rs_gpu_text_validate_direct_positions(
                reinterpret_cast<const SkiaRsPoint*>(leftTop.data()), leftTop.size()))) { return std::nullopt; }
    std::optional<SkRect> safeBounds = reconstruct_safe_bounds(leftTop, glyphVector, actionType, inset);
    if (!buffer.validate(safeBounds.has_value())) { return std::nullopt; }
    return VertexFiller{maskFormat, creationMatrix, *safeBounds, leftTop, canDrawDirect};
}

// -- PathOpSubmitter ------------------------------------------------------------------------------
class PathOpSubmitter {
public: PathOpSubmitter() = delete;
    PathOpSubmitter(const PathOpSubmitter&) = delete;
    const PathOpSubmitter& operator=(const PathOpSubmitter&) = delete;
    PathOpSubmitter(PathOpSubmitter&& that)
            : fIDsOrPaths{std::exchange(const_cast<SkSpan<IDOrPath>&>(that.fIDsOrPaths), SkSpan<IDOrPath>{})}
            , fPositions{that.fPositions}
            , fStrikeToSourceScale{that.fStrikeToSourceScale}
            , fIsAntiAliased{that.fIsAntiAliased}
            , fStrikePromise{std::move(that.fStrikePromise)} {}
    PathOpSubmitter& operator=(PathOpSubmitter&& that) {
        this->~PathOpSubmitter();
        new (this) PathOpSubmitter{std::move(that)};
        return *this;
    }
    PathOpSubmitter(bool isAntiAliased, SkScalar strikeToSourceScale, SkSpan<SkPoint> positions,
                    SkSpan<IDOrPath> idsOrPaths, SkStrikePromise&& strikePromise) : fIDsOrPaths{idsOrPaths}
            , fPositions{positions}
            , fStrikeToSourceScale{strikeToSourceScale}
            , fIsAntiAliased{isAntiAliased}
            , fStrikePromise{std::move(strikePromise)} { SkASSERT(!fPositions.empty()); }
    ~PathOpSubmitter() {
        for (auto& idOrPath : fIDsOrPaths) { idOrPath.~IDOrPath(); }
    }
    static PathOpSubmitter Make(SkZip<const SkGlyphID, const SkPoint> accepted, bool isAntiAliased,
                                SkScalar strikeToSourceScale, SkStrikePromise&& strikePromise, SubRunAllocator* alloc) {
        auto mapToIDOrPath = [](SkGlyphID glyphID) { return IDOrPath{glyphID}; };
        IDOrPath* const rawIDsOrPaths =
                alloc->makeUniqueArray<IDOrPath>(get_glyphIDs(accepted), mapToIDOrPath).release();
        return PathOpSubmitter{isAntiAliased, strikeToSourceScale, alloc->makePODSpan(get_positions(accepted)),
                               SkSpan(rawIDsOrPaths, accepted.size()), std::move(strikePromise)};
    }
    int unflattenSize() const { return fPositions.size_bytes() + fIDsOrPaths.size_bytes(); }
    void flatten(SkWriteBuffer& buffer) const {
        fStrikePromise.flatten(buffer);
        buffer.writeBool(fIsAntiAliased);
        buffer.writeScalar(fStrikeToSourceScale);
        buffer.writePointArray(fPositions);
        for (IDOrPath& idOrPath : fIDsOrPaths) { buffer.writeInt(idOrPath.fGlyphID); }
    }
    static std::optional<PathOpSubmitter> MakeFromBuffer(SkReadBuffer& buffer, SubRunAllocator* alloc,
                                                         const SkStrikeClient* client) {
        std::optional<SkStrikePromise> strikePromise = SkStrikePromise::MakeFromBuffer(
                buffer, client, SkStrikeCache::GlobalStrikeCache());
        if (!buffer.validate(strikePromise.has_value())) { return std::nullopt; }
        bool isAntiAlias = buffer.readBool();
        SkScalar strikeToSourceScale = buffer.readScalar();
        if (!buffer.validate(SkIsFinite(strikeToSourceScale) && 0 < strikeToSourceScale)) { return std::nullopt; }
        SkSpan<SkPoint> positions = make_points_from_buffer(buffer, alloc);
        if (positions.empty()) { return std::nullopt; }
        const int glyphCount = SkCount(positions);
        if (!buffer.validateCanReadN<int>(glyphCount)) { return std::nullopt; }
        auto idsOrPaths = SkSpan(alloc->makeUniqueArray<IDOrPath>(glyphCount).release(), glyphCount);
        for (auto& idOrPath : idsOrPaths) { idOrPath.fGlyphID = SkTo<SkGlyphID>(buffer.readInt()); }
        if (!buffer.isValid()) { return std::nullopt; }
        return PathOpSubmitter{isAntiAlias, strikeToSourceScale, positions, idsOrPaths,
                               std::move(strikePromise.value())};
    }
    void submitDraws(SkCanvas* canvas, SkPoint drawOrigin, const SkPaint& paint) const {
        fConvertIDsToPaths([&]() {
            if (SkStrike* strike = fStrikePromise.strike()) {
                strike->glyphIDsToPaths(fIDsOrPaths);
                fStrikePromise.resetStrike();
            }
        });
        SkPaint runPaint{paint};
        runPaint.setAntiAlias(fIsAntiAliased);
        SkMaskFilterBase* maskFilter = as_MFB(runPaint.getMaskFilter());
        SkMatrix strikeToSource = sk_mat(skia_rs_gpu_text_compute_strike_to_source_matrix(
                fStrikeToSourceScale, rs_pt(drawOrigin)));
        SkStrokeRec style(runPaint);
        bool needsExactCTM = skia_rs_gpu_text_path_submit_needs_exact_ctm(runPaint.getShader() != nullptr,
                runPaint.getPathEffect() != nullptr, style.isFillStyle() || style.isHairlineStyle(),
                maskFilter != nullptr && !maskFilter->asABlur(nullptr));
        if (!needsExactCTM) {
            SkMaskFilterBase::BlurRec blurRec;
            if (maskFilter != nullptr && maskFilter->asABlur(&blurRec)) {
                runPaint.setMaskFilter(SkMaskFilter::MakeBlur(blurRec.fStyle, blurRec.fSigma / fStrikeToSourceScale));
            }
            for (auto [idOrPath, pos] : SkMakeZip(fIDsOrPaths, fPositions)) {
                SkMatrix pathMatrix = strikeToSource;
                pathMatrix.postTranslate(pos.x(), pos.y());
                SkAutoCanvasRestore acr(canvas, true);
                canvas->concat(pathMatrix);
                canvas->drawPath(idOrPath.fPath, runPaint);
            }
        } else {
            for (auto [idOrPath, pos] : SkMakeZip(fIDsOrPaths, fPositions)) {
                SkMatrix pathMatrix = strikeToSource;
                pathMatrix.postTranslate(pos.x(), pos.y());
                SkPath deviceOutline = idOrPath.fPath.makeTransform(pathMatrix);
                deviceOutline.setIsVolatile(true);
                canvas->drawPath(deviceOutline, runPaint);
            }
        }
    }
private: const SkSpan<IDOrPath> fIDsOrPaths;
    const SkSpan<const SkPoint> fPositions;
    const SkScalar fStrikeToSourceScale;
    const bool fIsAntiAliased;
    mutable SkStrikePromise fStrikePromise;
    mutable SkOnce fConvertIDsToPaths;
};

// -- PathSubRun -----------------------------------------------------------------------------------
class PathSubRun final : public SubRun {
public: PathSubRun(PathOpSubmitter&& pathDrawing) : fPathDrawing(std::move(pathDrawing)) {}
    static SubRunOwner Make(SkZip<const SkGlyphID, const SkPoint> accepted, bool isAntiAliased,
                            SkScalar strikeToSourceScale, SkStrikePromise&& strikePromise, SubRunAllocator* alloc) {
        return alloc->makeUnique<PathSubRun>(PathOpSubmitter::Make(
                accepted, isAntiAliased, strikeToSourceScale, std::move(strikePromise), alloc));
    }
    void draw(SkCanvas* canvas, SkPoint drawOrigin, const SkPaint& paint, sk_sp<SkRefCnt>,
              const AtlasDrawDelegate&) const override { fPathDrawing.submitDraws(canvas, drawOrigin, paint); }
    int unflattenSize() const override { return sizeof(PathSubRun) + fPathDrawing.unflattenSize(); }
    bool canReuse(const SkPaint&, const SkMatrix&) const override { return true; }
    const AtlasSubRun* testingOnly_atlasSubRun() const override { return nullptr; }
    static SubRunOwner MakeFromBuffer(SkReadBuffer& buffer, const SkMatrix&, SubRunAllocator* alloc,
                                      const SkStrikeClient* client) {
        auto pathOpSubmitter = PathOpSubmitter::MakeFromBuffer(buffer, alloc, client);
        if (!buffer.validate(pathOpSubmitter.has_value())) { return nullptr; }
        return alloc->makeUnique<PathSubRun>(std::move(*pathOpSubmitter));
    }
protected: SubRunStreamTag subRunStreamTag() const override { return SubRunStreamTag::kPathStreamTag; }
    void doFlatten(SkWriteBuffer& buffer) const override { fPathDrawing.flatten(buffer); }
private: PathOpSubmitter fPathDrawing;
};

// -- DrawableOpSubmitter --------------------------------------------------------------------------
class DrawableOpSubmitter {
public: DrawableOpSubmitter() = delete;
    DrawableOpSubmitter(const DrawableOpSubmitter&) = delete;
    const DrawableOpSubmitter& operator=(const DrawableOpSubmitter&) = delete;
    DrawableOpSubmitter(DrawableOpSubmitter&& that) : fStrikeToSourceScale{that.fStrikeToSourceScale}
            , fPositions{that.fPositions}
            , fIDsOrDrawables{that.fIDsOrDrawables}
            , fStrikePromise{std::move(that.fStrikePromise)} {}
    DrawableOpSubmitter& operator=(DrawableOpSubmitter&& that) {
        this->~DrawableOpSubmitter();
        new (this) DrawableOpSubmitter{std::move(that)};
        return *this;
    }
    DrawableOpSubmitter(SkScalar strikeToSourceScale, SkSpan<SkPoint> positions,
                        SkSpan<IDOrDrawable> idsOrDrawables, SkStrikePromise&& strikePromise)
            : fStrikeToSourceScale{strikeToSourceScale}
            , fPositions{positions}
            , fIDsOrDrawables{idsOrDrawables}
            , fStrikePromise(std::move(strikePromise)) { SkASSERT(!fPositions.empty()); }
    static DrawableOpSubmitter Make(SkZip<const SkGlyphID, const SkPoint> accepted, SkScalar strikeToSourceScale,
                                    SkStrikePromise&& strikePromise, SubRunAllocator* alloc) {
        auto mapToIDOrDrawable = [](const SkGlyphID glyphID) { return IDOrDrawable{glyphID}; };
        return DrawableOpSubmitter{
                strikeToSourceScale, alloc->makePODSpan(get_positions(accepted)),
                alloc->makePODArray<IDOrDrawable>(get_glyphIDs(accepted), mapToIDOrDrawable), std::move(strikePromise)};
    }
    int unflattenSize() const { return fPositions.size_bytes() + fIDsOrDrawables.size_bytes(); }
    void flatten(SkWriteBuffer& buffer) const {
        fStrikePromise.flatten(buffer);
        buffer.writeScalar(fStrikeToSourceScale);
        buffer.writePointArray(fPositions);
        for (IDOrDrawable idOrDrawable : fIDsOrDrawables) { buffer.writeInt(idOrDrawable.fGlyphID); }
    }
    static std::optional<DrawableOpSubmitter> MakeFromBuffer(SkReadBuffer& buffer, SubRunAllocator* alloc,
                                                             const SkStrikeClient* client) {
        std::optional<SkStrikePromise> strikePromise = SkStrikePromise::MakeFromBuffer(
                buffer, client, SkStrikeCache::GlobalStrikeCache());
        if (!buffer.validate(strikePromise.has_value())) { return std::nullopt; }
        SkScalar strikeToSourceScale = buffer.readScalar();
        if (!buffer.validate(SkIsFinite(strikeToSourceScale) && 0 < strikeToSourceScale)) { return std::nullopt; }
        SkSpan<SkPoint> positions = make_points_from_buffer(buffer, alloc);
        if (positions.empty()) { return std::nullopt; }
        const int glyphCount = SkCount(positions);
        if (!buffer.validateCanReadN<int>(glyphCount)) { return std::nullopt; }
        auto idsOrDrawables = alloc->makePODArray<IDOrDrawable>(glyphCount);
        for (int i = 0; i < SkToInt(glyphCount); ++i) {
            idsOrDrawables[i].fGlyphID = SkTo<SkGlyphID>(buffer.readInt());
        }
        if (!buffer.isValid()) { return std::nullopt; }
        return DrawableOpSubmitter{strikeToSourceScale, positions, SkSpan(idsOrDrawables, glyphCount),
                                   std::move(strikePromise.value())};
    }
    void submitDraws(SkCanvas* canvas, SkPoint drawOrigin, const SkPaint& paint) const {
        fConvertIDsToDrawables([&]() {
            fStrikePromise.strike()->glyphIDsToDrawables(fIDsOrDrawables);
        });
        SkMatrix strikeToSource = sk_mat(skia_rs_gpu_text_compute_strike_to_source_matrix(
                fStrikeToSourceScale, rs_pt(drawOrigin)));
        for (auto [i, position] : SkMakeEnumerate(fPositions)) {
            SkDrawable* drawable = fIDsOrDrawables[i].fDrawable;
            if (drawable == nullptr) {
                fStrikePromise.strike()->verifyPinnedStrike();
                SkDEBUGFAIL("Drawable should not be nullptr.");
                continue;
            }
            SkMatrix pathMatrix = strikeToSource;
            pathMatrix.postTranslate(position.x(), position.y());
            SkAutoCanvasRestore acr(canvas, false);
            SkRect drawableBounds = drawable->getBounds();
            pathMatrix.mapRect(&drawableBounds);
            canvas->saveLayer(&drawableBounds, &paint);
            drawable->draw(canvas, &pathMatrix);
        }
    }
private: const SkScalar fStrikeToSourceScale;
    const SkSpan<SkPoint> fPositions;
    const SkSpan<IDOrDrawable> fIDsOrDrawables;
    mutable SkStrikePromise fStrikePromise;
    mutable SkOnce fConvertIDsToDrawables;
};

// -- DrawableSubRun -------------------------------------------------------------------------------
class DrawableSubRun : public SubRun {
public: DrawableSubRun(DrawableOpSubmitter&& drawingDrawing) : fDrawingDrawing(std::move(drawingDrawing)) {}
    static SubRunOwner Make(SkZip<const SkGlyphID, const SkPoint> drawables, SkScalar strikeToSourceScale,
                            SkStrikePromise&& strikePromise, SubRunAllocator* alloc) {
        return alloc->makeUnique<DrawableSubRun>(DrawableOpSubmitter::Make(
                drawables, strikeToSourceScale, std::move(strikePromise), alloc));
    }
    static SubRunOwner MakeFromBuffer(SkReadBuffer& buffer, const SkMatrix&, SubRunAllocator* alloc,
                                      const SkStrikeClient* client) {
        auto drawableOpSubmitter = DrawableOpSubmitter::MakeFromBuffer(buffer, alloc, client);
        if (!buffer.validate(drawableOpSubmitter.has_value())) { return nullptr; }
        return alloc->makeUnique<DrawableSubRun>(std::move(*drawableOpSubmitter));
    }
    void draw(SkCanvas* canvas, SkPoint drawOrigin, const SkPaint& paint, sk_sp<SkRefCnt>,
              const AtlasDrawDelegate&) const override { fDrawingDrawing.submitDraws(canvas, drawOrigin, paint); }
    int unflattenSize() const override { return sizeof(DrawableSubRun) + fDrawingDrawing.unflattenSize(); }
    bool canReuse(const SkPaint&, const SkMatrix&) const override { return true; }
    const AtlasSubRun* testingOnly_atlasSubRun() const override { return nullptr; }
protected: SubRunStreamTag subRunStreamTag() const override { return SubRunStreamTag::kDrawableStreamTag; }
    void doFlatten(SkWriteBuffer& buffer) const override { fDrawingDrawing.flatten(buffer); }
private: DrawableOpSubmitter fDrawingDrawing;
};

// -- DirectMaskSubRun -----------------------------------------------------------------------------
class DirectMaskSubRun final : public AtlasSubRun {
public: static constexpr int kGlyphInsetting = 0;
    DirectMaskSubRun(VertexFiller&& vertexFiller, GlyphVector&& glyphVector)
            : AtlasSubRun{std::move(vertexFiller), std::move(glyphVector)} {}
    static SubRunOwner Make(SkRect creationBounds, SkZip<const SkPackedGlyphID, const SkPoint> accepted,
                            const SkMatrix& creationMatrix, SkStrikePromise&& strikePromise, MaskFormat maskType,
                            SubRunAllocator* alloc) {
        auto vertexFiller = VertexFiller::Make(
                maskType, creationMatrix, creationBounds, get_positions(accepted), alloc, kIsDirect);
        auto glyphVector = GlyphVector::Make(std::move(strikePromise), get_packedIDs(accepted), alloc);
        return alloc->makeUnique<DirectMaskSubRun>(std::move(vertexFiller), std::move(glyphVector));
    }
    static SubRunOwner MakeFromBuffer(SkReadBuffer& buffer, const SkMatrix& initialPositionMatrix,
                                      SubRunAllocator* alloc, const SkStrikeClient* client) {
        auto glyphVector = GlyphVector::MakeFromBuffer(buffer, client, alloc);
        if (!buffer.validate(glyphVector.has_value())) { return nullptr; }
        auto vertexFiller = make_vertex_filler_from_buffer(
                buffer, alloc, &glyphVector.value(), skglyph::kDirectMask, kGlyphInsetting);
        if (!buffer.validate(vertexFiller.has_value())) { return nullptr; }
        if (!buffer.validate(vertexFiller->creationMatrix() == initialPositionMatrix)) { return nullptr; }
        SkASSERT(buffer.isValid());
        return alloc->makeUnique<DirectMaskSubRun>(std::move(*vertexFiller), std::move(*glyphVector));
    }
    void draw(SkCanvas*, SkPoint drawOrigin, const SkPaint& paint, sk_sp<SkRefCnt> subRunStorage,
              const AtlasDrawDelegate& drawAtlas) const override {
        drawAtlas(this, drawOrigin, paint, std::move(subRunStorage), {this->glyphSrcPadding(), false,
                   fVertexFiller.isLCD(), fVertexFiller.maskFormat()});
    }
    int unflattenSize() const override {
        return sizeof(DirectMaskSubRun) + fGlyphVector.unflattenSize() + fVertexFiller.unflattenSize();
    }
    int glyphSrcPadding() const override { return kGlyphInsetting; }
    std::tuple<bool, SkRect> deviceRectAndNeedsTransform(const SkMatrix& positionMatrix) const override {
        auto [integerTranslate, deviceRect] = fVertexFiller.deviceRectAndCheckTransform(positionMatrix);
        return {!integerTranslate, deviceRect};
    }
    GlyphParams glyphParams() const override { return {false, fVertexFiller.isLCD(), true}; }
    bool canReuse(const SkPaint&, const SkMatrix& positionMatrix) const override {
        auto [reuse, _] = fVertexFiller.deviceRectAndCheckTransform(positionMatrix);
        return reuse;
    }
    const AtlasSubRun* testingOnly_atlasSubRun() const override { return this; }
protected: SubRunStreamTag subRunStreamTag() const override { return SubRunStreamTag::kDirectMaskStreamTag; }
    void doFlatten(SkWriteBuffer& buffer) const override {
        fGlyphVector.flatten(buffer);
        flatten_vertex_filler(buffer, fVertexFiller);
    }
};

// -- TransformedMaskSubRun ------------------------------------------------------------------------
class TransformedMaskSubRun final : public AtlasSubRun {
public: static constexpr int kGlyphInsetting = 0;
    TransformedMaskSubRun(bool isBigEnough, VertexFiller&& vertexFiller, GlyphVector&& glyphVector)
            : AtlasSubRun{std::move(vertexFiller), std::move(glyphVector)}
            , fIsBigEnough{isBigEnough} {}
    static SubRunOwner Make(SkZip<const SkPackedGlyphID, const SkPoint> accepted,
                            const SkMatrix& initialPositionMatrix, SkStrikePromise&& strikePromise,
                            SkMatrix creationMatrix, SkRect creationBounds, MaskFormat maskType,
                            SubRunAllocator* alloc) {
        auto vertexFiller = VertexFiller::Make(maskType, creationMatrix, creationBounds, get_positions(accepted),
                                               alloc, kIsTransformed);
        GlyphVector glyphVector = GlyphVector::Make(std::move(strikePromise), get_packedIDs(accepted), alloc);
        return alloc->makeUnique<TransformedMaskSubRun>(AtlasSubRun::IsBigEnough(initialPositionMatrix),
                std::move(vertexFiller), std::move(glyphVector));
    }
    static SubRunOwner MakeFromBuffer(SkReadBuffer& buffer, const SkMatrix&, SubRunAllocator* alloc,
                                      const SkStrikeClient* client) {
        auto glyphVector = GlyphVector::MakeFromBuffer(buffer, client, alloc);
        if (!buffer.validate(glyphVector.has_value())) { return nullptr; }
        auto vertexFiller = make_vertex_filler_from_buffer(
                buffer, alloc, &glyphVector.value(), skglyph::kMask, kGlyphInsetting);
        if (!buffer.validate(vertexFiller.has_value())) { return nullptr; }
        return alloc->makeUnique<TransformedMaskSubRun>(AtlasSubRun::IsBigEnough(vertexFiller->creationMatrix()),
                std::move(*vertexFiller), std::move(*glyphVector));
    }
    int unflattenSize() const override {
        return sizeof(TransformedMaskSubRun) + fGlyphVector.unflattenSize() + fVertexFiller.unflattenSize();
    }
    bool canReuse(const SkPaint&, const SkMatrix&) const override { return fIsBigEnough; }
    const AtlasSubRun* testingOnly_atlasSubRun() const override { return this; }
    int glyphSrcPadding() const override { return 1; }
    void draw(SkCanvas*, SkPoint drawOrigin, const SkPaint& paint, sk_sp<SkRefCnt> subRunStorage,
              const AtlasDrawDelegate& drawAtlas) const override {
        drawAtlas(this, drawOrigin, paint, std::move(subRunStorage), {this->glyphSrcPadding(), false,
                   fVertexFiller.isLCD(), fVertexFiller.maskFormat()});
    }
    std::tuple<bool, SkRect> deviceRectAndNeedsTransform(const SkMatrix& positionMatrix) const override {
        auto [_, deviceRect] = fVertexFiller.deviceRectAndCheckTransform(positionMatrix);
        return {true, deviceRect};
    }
    GlyphParams glyphParams() const override { return {false, fVertexFiller.isLCD(), true}; }
protected: SubRunStreamTag subRunStreamTag() const override { return SubRunStreamTag::kTransformMaskStreamTag; }
    void doFlatten(SkWriteBuffer& buffer) const override {
        fGlyphVector.flatten(buffer);
        flatten_vertex_filler(buffer, fVertexFiller);
    }
private: const bool fIsBigEnough;
};
#if !defined(SK_DISABLE_SDF_TEXT)
// -- SDFTSubRun -----------------------------------------------------------------------------------
class SDFTSubRun final : public AtlasSubRun {
public: static constexpr int kGlyphInsetting = SK_DistanceFieldInset;
    SDFTSubRun(bool useLCDText, bool antiAliased, const SDFTMatrixRange& matrixRange, VertexFiller&& vertexFiller,
               GlyphVector&& glyphVector) : AtlasSubRun{std::move(vertexFiller), std::move(glyphVector)}
            , fUseLCDText{useLCDText}
            , fAntiAliased{antiAliased}
            , fMatrixRange{matrixRange} { SkASSERT_RELEASE(fVertexFiller.maskFormat() == MaskFormat::kA8); }
    static SubRunOwner Make(SkZip<const SkPackedGlyphID, const SkPoint> accepted, const SkFont& runFont,
                            SkStrikePromise&& strikePromise, const SkMatrix& creationMatrix, SkRect creationBounds,
                            const SDFTMatrixRange& matrixRange, SubRunAllocator* alloc) {
        auto vertexFiller = VertexFiller::Make(MaskFormat::kA8, creationMatrix, creationBounds,
                                               get_positions(accepted), alloc, kIsTransformed);
        GlyphVector glyphVector = GlyphVector::Make(std::move(strikePromise), get_packedIDs(accepted), alloc);
        return alloc->makeUnique<SDFTSubRun>(runFont.getEdging() == SkFont::Edging::kSubpixelAntiAlias,
                skia_rs_gpu_text_has_some_aa(static_cast<uint8_t>(runFont.getEdging())), matrixRange,
                std::move(vertexFiller), std::move(glyphVector));
    }
    static SubRunOwner MakeFromBuffer(SkReadBuffer& buffer, const SkMatrix&, SubRunAllocator* alloc,
                                      const SkStrikeClient* client) {
        const bool useLCD = buffer.readBool();
        const bool isAntiAliased = buffer.readBool();
        SDFTMatrixRange matrixRange = SDFTMatrixRange::MakeFromBuffer(buffer);
        if (!buffer.isValid()) { return nullptr; }
        auto glyphVector = GlyphVector::MakeFromBuffer(buffer, client, alloc);
        if (!buffer.validate(glyphVector.has_value())) { return nullptr; }
        auto vertexFiller = make_vertex_filler_from_buffer(
                buffer, alloc, &glyphVector.value(), skglyph::kSDFT, kGlyphInsetting);
        if (!buffer.validate(vertexFiller.has_value())) { return nullptr; }
        if (!buffer.validate(vertexFiller->maskFormat() == MaskFormat::kA8)) { return nullptr; }
        return alloc->makeUnique<SDFTSubRun>(useLCD, isAntiAliased, matrixRange, std::move(*vertexFiller),
                                             std::move(*glyphVector));
    }
    int unflattenSize() const override {
        return sizeof(SDFTSubRun) + GlyphVector::Size(fGlyphVector.glyphCount()) + fVertexFiller.unflattenSize();
    }
    bool canReuse(const SkPaint&, const SkMatrix& positionMatrix) const override {
        return fMatrixRange.matrixInRange(positionMatrix);
    }
    const AtlasSubRun* testingOnly_atlasSubRun() const override { return this; }
    int glyphSrcPadding() const override { return kGlyphInsetting; }
    void draw(SkCanvas*, SkPoint drawOrigin, const SkPaint& paint, sk_sp<SkRefCnt> subRunStorage,
              const AtlasDrawDelegate& drawAtlas) const override {
        drawAtlas(this, drawOrigin, paint, std::move(subRunStorage),
                  {this->glyphSrcPadding(), true, fUseLCDText, skgpu::MaskFormat::kA8});
    }
    std::tuple<bool, SkRect> deviceRectAndNeedsTransform(const SkMatrix& positionMatrix) const override {
        auto [_, deviceRect] = fVertexFiller.deviceRectAndCheckTransform(positionMatrix);
        return {true, deviceRect};
    }
    GlyphParams glyphParams() const override { return {true, fUseLCDText, fAntiAliased}; }
protected: SubRunStreamTag subRunStreamTag() const override { return SubRunStreamTag::kSDFTStreamTag; }
    void doFlatten(SkWriteBuffer& buffer) const override {
        buffer.writeBool(fUseLCDText);
        buffer.writeBool(fAntiAliased);
        fMatrixRange.flatten(buffer);
        fGlyphVector.flatten(buffer);
        flatten_vertex_filler(buffer, fVertexFiller);
    }
private: const bool fUseLCDText;
    const bool fAntiAliased;
    const SDFTMatrixRange fMatrixRange;
};
#endif  // !defined(SK_DISABLE_SDF_TEXT)

template <typename AddSingleMaskFormat>
void add_multi_mask_format(AddSingleMaskFormat addSingleMaskFormat,
        SkZip<const SkPackedGlyphID, const SkPoint, const SkMask::Format> accepted) {
    if (accepted.empty()) { return; }
    auto maskSpan = accepted.get<2>();
    STArray<64, uint8_t> rawFormats;
    rawFormats.resize(SkToInt(maskSpan.size()));
    for (size_t i = 0; i < maskSpan.size(); ++i) { rawFormats[SkToInt(i)] = static_cast<uint8_t>(maskSpan[i]); }
    STArray<8, FfiMaskFormatRun> runs;
    runs.resize(SkToInt(maskSpan.size()));
    size_t runCount = skia_rs_gpu_text_partition_multi_mask_format(
            rawFormats.data(), rawFormats.size(), runs.data(), runs.size());
    for (size_t r = 0; r < runCount; ++r) {
        auto interval = accepted.subspan(runs[SkToInt(r)].start, runs[SkToInt(r)].count);
        auto glyphsWithSameFormat = SkMakeZip(interval.get<0>(), interval.get<1>());
        addSingleMaskFormat(glyphsWithSameFormat, static_cast<MaskFormat>(runs[SkToInt(r)].format));
    }
}

SkScalar find_maximum_glyph_dimension(StrikeForGPU* strike, SkSpan<const SkGlyphID> glyphs) {
    StrikeMutationMonitor m{strike};
    SkScalar maxDimension = 0;
    for (SkGlyphID glyphID : glyphs) {
        SkGlyphDigest digest = strike->digestFor(kMask, SkPackedGlyphID{glyphID});
        maxDimension = std::max(static_cast<SkScalar>(digest.maxDimension()), maxDimension);
    }
    return maxDimension;
}
#if !defined(SK_DISABLE_SDF_TEXT)
std::tuple<SkZip<const SkPackedGlyphID, const SkPoint>, SkZip<SkGlyphID, SkPoint>, SkRect>
prepare_for_SDFT_drawing(StrikeForGPU* strike, const SkMatrix& creationMatrix,
                         SkZip<const SkGlyphID, const SkPoint> source,
                         SkZip<SkPackedGlyphID, SkPoint> acceptedBuffer, SkZip<SkGlyphID, SkPoint> rejectedBuffer) {
    int acceptedSize = 0, rejectedSize = 0;
    FfiGlyphRect boundingRect = empty_rs_glyph_rect();
    StrikeMutationMonitor m{strike};
    for (const auto [glyphID, pos] : source) {
        if (!SkIsFinite(pos.x(), pos.y())) { continue; }
        const SkPackedGlyphID packedID{glyphID};
        const SkGlyphDigest digest = strike->digestFor(skglyph::kSDFT, packedID);
        auto post = skia_rs_gpu_text_prepare_transformed_post_step(
                static_cast<uint8_t>(digest.actionFor(skglyph::kSDFT)), to_rs_glyph_rect(digest.bounds()),
                SDFTSubRun::kGlyphInsetting, rs_mat(&creationMatrix), rs_pt(pos), boundingRect);
        if (post.outcome == 1) {
            boundingRect = post.updated_bounding_rect;
            acceptedBuffer[acceptedSize++] = std::make_tuple(packedID, sk_pt(post.left_top));
        } else if (post.outcome == 2) { rejectedBuffer[rejectedSize++] = std::make_tuple(glyphID, pos); }
    }
    return {acceptedBuffer.first(acceptedSize), rejectedBuffer.first(rejectedSize),
            rs_glyph_rect_to_skrect(boundingRect)};
}
#endif

std::tuple<SkZip<const SkPackedGlyphID, const SkPoint, const SkMask::Format>, SkZip<SkGlyphID, SkPoint>, SkRect>
prepare_for_direct_mask_drawing(StrikeForGPU* strike, const SkMatrix& positionMatrix,
                                SkZip<const SkGlyphID, const SkPoint> source,
                                SkZip<SkPackedGlyphID, SkPoint, SkMask::Format> acceptedBuffer,
                                SkZip<SkGlyphID, SkPoint> rejectedBuffer, skglyph::ActionType actionType) {
    SkASSERT(skia_rs_gpu_text_valid_direct_creation_matrix(rs_mat(&positionMatrix)));
    const SkIPoint mask = strike->roundingSpec().ignorePositionFieldMask;
    const SkPoint halfSampleFreq = strike->roundingSpec().halfAxisSampleFreq;
    SkMatrix positionMatrixWithRounding = sk_mat(skia_rs_gpu_text_direct_mask_rounding_matrix(
            rs_mat(&positionMatrix), rs_pt(halfSampleFreq)));
    int acceptedSize = 0, rejectedSize = 0;
    FfiGlyphRect boundingRect = empty_rs_glyph_rect();
    StrikeMutationMonitor m{strike};
    for (auto [glyphID, pos] : source) {
        auto pre = skia_rs_gpu_text_prepare_direct_mask_pre_step(
                glyphID, rs_pt(pos), rs_mat(&positionMatrixWithRounding), {mask.fX, mask.fY});
        if (pre.status == 0) { continue; }
        if (pre.status == 1) {
            rejectedBuffer[rejectedSize++] = std::make_tuple(glyphID, pos);
            continue;
        }
        const SkPackedGlyphID packedID{pre.packed_glyph_id};
        const SkGlyphDigest digest = strike->digestFor(actionType, packedID);
        auto post = skia_rs_gpu_text_prepare_direct_mask_post_step(
                static_cast<uint8_t>(digest.actionFor(actionType)), to_rs_glyph_rect(digest.bounds()),
                pre.mapped_pos, boundingRect);
        if (post.outcome == 1) {
            boundingRect = post.updated_bounding_rect;
            acceptedBuffer[acceptedSize++] = std::make_tuple(packedID, sk_pt(post.left_top), digest.maskFormat());
        } else if (post.outcome == 2) { rejectedBuffer[rejectedSize++] = std::make_tuple(glyphID, pos); }
    }
    return {acceptedBuffer.first(acceptedSize), rejectedBuffer.first(rejectedSize),
            rs_glyph_rect_to_skrect(boundingRect)};
}

std::tuple<SkZip<const SkPackedGlyphID, const SkPoint, const SkMask::Format>, SkZip<SkGlyphID, SkPoint>, SkRect>
prepare_for_mask_drawing(StrikeForGPU* strike, const SkMatrix& creationMatrix,
                         SkZip<const SkGlyphID, const SkPoint> source,
                         SkZip<SkPackedGlyphID, SkPoint, SkMask::Format> acceptedBuffer,
                         SkZip<SkGlyphID, SkPoint> rejectedBuffer) {
    int acceptedSize = 0, rejectedSize = 0;
    FfiGlyphRect boundingRect = empty_rs_glyph_rect();
    StrikeMutationMonitor m{strike};
    for (auto [glyphID, pos] : source) {
        if (!SkIsFinite(pos.x(), pos.y())) { continue; }
        const SkPackedGlyphID packedID{glyphID};
        const SkGlyphDigest digest = strike->digestFor(kMask, packedID);
        auto post = skia_rs_gpu_text_prepare_transformed_post_step(static_cast<uint8_t>(digest.actionFor(kMask)),
                to_rs_glyph_rect(digest.bounds()), TransformedMaskSubRun::kGlyphInsetting, rs_mat(&creationMatrix),
                rs_pt(pos), boundingRect);
        if (post.outcome == 1) {
            boundingRect = post.updated_bounding_rect;
            acceptedBuffer[acceptedSize++] = std::make_tuple(packedID, sk_pt(post.left_top), digest.maskFormat());
        } else if (post.outcome == 2) { rejectedBuffer[rejectedSize++] = std::make_tuple(glyphID, pos); }
    }
    return {acceptedBuffer.first(acceptedSize), rejectedBuffer.first(rejectedSize),
            rs_glyph_rect_to_skrect(boundingRect)};
}

std::tuple<SkZip<const SkGlyphID, const SkPoint>, SkZip<SkGlyphID, SkPoint>>
prepare_for_path_drawing(StrikeForGPU* strike, SkZip<const SkGlyphID, const SkPoint> source,
                         SkZip<SkGlyphID, SkPoint> acceptedBuffer, SkZip<SkGlyphID, SkPoint> rejectedBuffer) {
    int acceptedSize = 0, rejectedSize = 0;
    StrikeMutationMonitor m{strike};
    for (const auto [glyphID, pos] : source) {
        if (!skia_rs_gpu_text_valid_glyph_position(pos.x(), pos.y())) { continue; }
        switch (strike->digestFor(skglyph::kPath, SkPackedGlyphID{glyphID}).actionFor(skglyph::kPath)) {
            case GlyphAction::kAccept: acceptedBuffer[acceptedSize++] = std::make_tuple(glyphID, pos);
                break;
            case GlyphAction::kReject: rejectedBuffer[rejectedSize++] = std::make_tuple(glyphID, pos);
                break;
            default: break;
        }
    }
    return {acceptedBuffer.first(acceptedSize), rejectedBuffer.first(rejectedSize)};
}

std::tuple<SkZip<const SkGlyphID, const SkPoint>, SkZip<SkGlyphID, SkPoint>>
prepare_for_drawable_drawing(StrikeForGPU* strike, SkZip<const SkGlyphID, const SkPoint> source,
                             SkZip<SkGlyphID, SkPoint> acceptedBuffer, SkZip<SkGlyphID, SkPoint> rejectedBuffer) {
    int acceptedSize = 0, rejectedSize = 0;
    StrikeMutationMonitor m{strike};
    for (const auto [glyphID, pos] : source) {
        if (!skia_rs_gpu_text_valid_glyph_position(pos.x(), pos.y())) { continue; }
        switch (strike->digestFor(skglyph::kDrawable, SkPackedGlyphID{glyphID}).actionFor(skglyph::kDrawable)) {
            case GlyphAction::kAccept: acceptedBuffer[acceptedSize++] = std::make_tuple(glyphID, pos);
                break;
            case GlyphAction::kReject: rejectedBuffer[rejectedSize++] = std::make_tuple(glyphID, pos);
                break;
            default: break;
        }
    }
    return {acceptedBuffer.first(acceptedSize), rejectedBuffer.first(rejectedSize)};
}
#if !defined(SK_DISABLE_SDF_TEXT)
std::tuple<SkStrikeSpec, SkScalar, sktext::gpu::SDFTMatrixRange> make_sdft_strike_spec(const SkFont& font,
        const SkPaint& paint, const SkSurfaceProps& surfaceProps, const SkMatrix& deviceMatrix,
        const SkPoint& textLocation, const sktext::gpu::SubRunControl& control) {
    SkPaint dfPaint{paint};
    dfPaint.setMaskFilter(sktext::gpu::SDFMaskFilter::Make());
    auto [dfFont, strikeToSourceScale, matrixRange] = control.getSDFFont(font, deviceMatrix, textLocation);
    dfPaint.setStrokeWidth(paint.getStrokeWidth() / strikeToSourceScale);
    if (SkPathEffect* pathEffect = paint.getPathEffect(); pathEffect != nullptr) {
        if (auto info = as_PEB(pathEffect)->asADash()) {
            SkSpan<const SkScalar> src = info->fIntervals;
            SkASSERT(src.size() > 1);
            std::vector<SkScalar> scaledIntervals(src.size());
            SkScalar scaledPhase = skia_rs_gpu_text_scale_dash_intervals(
                    src.data(), src.size(), info->fPhase, strikeToSourceScale, scaledIntervals.data());
            auto scaledDashes = SkDashPathEffect::Make(scaledIntervals, scaledPhase);
            dfPaint.setPathEffect(scaledDashes);
        }
    }
    SkScalerContextFlags flags = SkScalerContextFlags::kNone;
    SkStrikeSpec strikeSpec = SkStrikeSpec::MakeMask(dfFont, dfPaint, surfaceProps, flags, SkMatrix::I());
    return std::make_tuple(std::move(strikeSpec), strikeToSourceScale, matrixRange);
}
#endif
}  // namespace

namespace sktext::gpu {
SubRun::~SubRun() = default;
void SubRun::flatten(SkWriteBuffer& buffer) const {
    buffer.writeInt(this->subRunStreamTag());
    this->doFlatten(buffer);
}

SubRunOwner SubRun::MakeFromBuffer(SkReadBuffer& buffer, const SkMatrix& initialPositionMatrix,
                                   SubRunAllocator* alloc, const SkStrikeClient* client) {
    int subRunTypeInt = buffer.readInt();
#if defined(SK_DISABLE_SDF_TEXT)
    constexpr bool kSdfDisabled = true;
#else
    constexpr bool kSdfDisabled = false;
#endif
    int32_t validatedTag = skia_rs_gpu_text_validate_subrun_stream_tag(subRunTypeInt, kSdfDisabled);
    if (!buffer.validate(validatedTag != 0)) { return nullptr; }
    switch (validatedTag) {
        case 1: return DirectMaskSubRun::MakeFromBuffer(buffer, initialPositionMatrix, alloc, client);
#if !defined(SK_DISABLE_SDF_TEXT)
        case 2: return SDFTSubRun::MakeFromBuffer(buffer, initialPositionMatrix, alloc, client);
#endif
        case 3: return TransformedMaskSubRun::MakeFromBuffer(buffer, initialPositionMatrix, alloc, client);
        case 4: return PathSubRun::MakeFromBuffer(buffer, initialPositionMatrix, alloc, client);
        case 5: return DrawableSubRun::MakeFromBuffer(buffer, initialPositionMatrix, alloc, client);
        default: return nullptr;
    }
}

SubRunContainer::SubRunContainer(const SkMatrix& initialPositionMatrix)
        : fInitialPositionMatrix{initialPositionMatrix} {}
void SubRunContainer::flattenAllocSizeHint(SkWriteBuffer& buffer) const {
    int unflattenSizeHint = 0;
    for (auto& subrun : fSubRuns) { unflattenSizeHint += subrun.unflattenSize(); }
    buffer.writeInt(unflattenSizeHint);
}

int SubRunContainer::AllocSizeHintFromBuffer(SkReadBuffer& buffer) {
    return skia_rs_gpu_text_sanitize_alloc_size_hint(buffer.readInt());
}

void SubRunContainer::flattenRuns(SkWriteBuffer& buffer) const {
    buffer.writeMatrix(fInitialPositionMatrix);
    int subRunCount = 0;
    for ([[maybe_unused]] auto& subRun : fSubRuns) { subRunCount += 1; }
    buffer.writeInt(subRunCount);
    for (auto& subRun : fSubRuns) { subRun.flatten(buffer); }
}

SubRunContainerOwner SubRunContainer::MakeFromBufferInAlloc(SkReadBuffer& buffer, const SkStrikeClient* client,
                                                            SubRunAllocator* alloc) {
    SkMatrix positionMatrix;
    buffer.readMatrix(&positionMatrix);
    if (!buffer.validate(positionMatrix.isFinite())) { return nullptr; }
    SubRunContainerOwner container = alloc->makeUnique<SubRunContainer>(positionMatrix);
    int subRunCount = buffer.readInt();
    if (!buffer.validate(subRunCount > 0)) { return nullptr; }
    for (int i = 0; i < subRunCount; ++i) {
        auto subRunOwner = SubRun::MakeFromBuffer(buffer, positionMatrix, alloc, client);
        if (!buffer.validate(subRunOwner != nullptr)) { return nullptr; }
        container->fSubRuns.append(std::move(subRunOwner));
    }
    return container;
}

size_t SubRunContainer::EstimateAllocSize(const GlyphRunList& glyphRunList) {
    return skia_rs_gpu_text_estimate_alloc_size(glyphRunList.totalGlyphCount(), glyphRunList.runCount(),
                                                alignof(DirectMaskSubRun), alignof(SkPoint),
                                                sizeof(DirectMaskSubRun), sizeof(SubRunContainer),
                                                sizeof(GlyphVector), alignof(max_align_t),
                                                GlyphVector_Concepts::kMaxGlyphTypeSize);
}

SubRunContainerOwner SubRunContainer::MakeInAlloc(const GlyphRunList& glyphRunList, const SkMatrix& positionMatrix,
                                                  const SkPaint& runPaint, SkStrikeDeviceInfo strikeDeviceInfo,
                                                  StrikeForGPUCacheInterface* strikeCache, SubRunAllocator* alloc,
                                                  SubRunCreationBehavior creationBehavior, const char* tag) {
    SkASSERT(alloc != nullptr);
    SkASSERT(strikeDeviceInfo.fSubRunControl != nullptr);
    SubRunContainerOwner container = alloc->makeUnique<SubRunContainer>(positionMatrix);
    if (strikeDeviceInfo.fSubRunControl == nullptr) { return container; }
    const SkSurfaceProps deviceProps = strikeDeviceInfo.fSurfaceProps;
    const SkScalerContextFlags scalerContextFlags = strikeDeviceInfo.fScalerContextFlags;
    const SubRunControl* subRunControl = strikeDeviceInfo.fSubRunControl;
#if !defined(SK_DISABLE_SDF_TEXT)
    const SkScalar maxMaskSize = subRunControl->maxSize();
#else
    const SkScalar maxMaskSize = 256;
#endif
    const int maxGlyphRunSize = glyphRunList.maxGlyphRunSize();
    STArray<64, SkPackedGlyphID> acceptedPackedGlyphIDs;
    STArray<64, SkGlyphID> acceptedGlyphIDs;
    STArray<64, SkPoint> acceptedPositions;
    STArray<64, SkMask::Format> acceptedFormats;
    acceptedPackedGlyphIDs.resize(maxGlyphRunSize);
    acceptedGlyphIDs.resize(maxGlyphRunSize);
    acceptedPositions.resize(maxGlyphRunSize);
    acceptedFormats.resize(maxGlyphRunSize);
    STArray<64, SkGlyphID> rejectedGlyphIDs;
    STArray<64, SkPoint> rejectedPositions;
    rejectedGlyphIDs.resize(maxGlyphRunSize);
    rejectedPositions.resize(maxGlyphRunSize);
    const auto rejectedBuffer = SkMakeZip(rejectedGlyphIDs, rejectedPositions);
    const SkPoint glyphRunListLocation = glyphRunList.sourceBounds().center();
    const bool canUseDirectMasks = skia_rs_gpu_text_valid_direct_creation_matrix(rs_mat(&positionMatrix));
    for (auto& glyphRun : glyphRunList) {
        SkZip<const SkGlyphID, const SkPoint> source = glyphRun.source();
        const SkFont& runFont = glyphRun.font();
        const SkScalar approximateDeviceTextSize = SkFontPriv::ApproximateTransformedTextSize(
                runFont, positionMatrix, glyphRunListLocation);
        if (skia_rs_gpu_text_can_enter_atlas_mask_path(static_cast<uint8_t>(runPaint.getStyle()),
                                                       runPaint.getStrokeWidth(), approximateDeviceTextSize,
                                                       maxMaskSize)) {
#if !defined(SK_DISABLE_SDF_TEXT)
            if (subRunControl->isSDFT(approximateDeviceTextSize, runPaint, positionMatrix)) {
                const auto& [strikeSpec, strikeToSourceScale, matrixRange] = make_sdft_strike_spec(
                        runFont, runPaint, deviceProps, positionMatrix, glyphRunListLocation, *subRunControl);
                auto sdftRes = skia_rs_gpu_text_compute_sdft_creation_matrix(
                        strikeToSourceScale, matrixRange.isValid());
                if (sdftRes.valid) {
                    SkMatrix sdftMat = sk_mat(sdftRes.creation_matrix);
                    sk_sp<StrikeForGPU> strike = strikeSpec.findOrCreateScopedStrike(strikeCache);
                    auto acceptedBuffer = SkMakeZip(acceptedPackedGlyphIDs, acceptedPositions);
                    auto [accepted, rejected, creationBounds] = prepare_for_SDFT_drawing(
                            strike.get(), sdftMat, source, acceptedBuffer, rejectedBuffer);
                    source = rejected;
                    if (creationBehavior == kAddSubRuns && !accepted.empty()) {
                        container->fSubRuns.append(SDFTSubRun::Make(accepted, runFont, strike->strikePromise(),
                                                                    sdftMat, creationBounds, matrixRange, alloc));
                    }
                }
            }
#endif
            const bool needsAutoLayer = runPaint.getMaskFilter() &&
                    as_MFB(runPaint.getMaskFilter())->getFormat() == SkMask::k3D_Format;
            if (!source.empty() && canUseDirectMasks && !needsAutoLayer) {
                SkStrikeSpec strikeSpec = SkStrikeSpec::MakeMask(
                        runFont, runPaint, deviceProps, scalerContextFlags, positionMatrix);
                sk_sp<StrikeForGPU> strike = strikeSpec.findOrCreateScopedStrike(strikeCache);
                auto acceptedBuffer = SkMakeZip(acceptedPackedGlyphIDs, acceptedPositions, acceptedFormats);
                const skglyph::ActionType actionType =
                        subRunControl->useBilerp() ? skglyph::kMask : skglyph::kDirectMask;
                auto [accepted, rejected, creationBounds] = prepare_for_direct_mask_drawing(
                        strike.get(), positionMatrix, source, acceptedBuffer, rejectedBuffer, actionType);
                source = rejected;
                if (creationBehavior == kAddSubRuns && !accepted.empty()) {
                    auto addGlyphsWithSameFormat = [&, bounds = creationBounds](
                                    SkZip<const SkPackedGlyphID, const SkPoint> subrun, MaskFormat format) {
                                container->fSubRuns.append(DirectMaskSubRun::Make(bounds, subrun,
                                        container->initialPosition(), strike->strikePromise(), format, alloc));
                            };
                    add_multi_mask_format(addGlyphsWithSameFormat, accepted);
                }
            }
        }
        if (!source.empty()) {
            auto [strikeSpec, strikeToSourceScale] =
                    SkStrikeSpec::MakePath(runFont, runPaint, deviceProps, scalerContextFlags);
            if (!SkScalarNearlyZero(strikeToSourceScale)) {
                sk_sp<StrikeForGPU> strike = strikeSpec.findOrCreateScopedStrike(strikeCache);
                auto acceptedBuffer = SkMakeZip(acceptedGlyphIDs, acceptedPositions);
                auto [accepted, rejected] = prepare_for_drawable_drawing(
                        strike.get(), source, acceptedBuffer, rejectedBuffer);
                source = rejected;
                if (creationBehavior == kAddSubRuns && !accepted.empty()) {
                    container->fSubRuns.append(DrawableSubRun::Make(
                            accepted, strikeToSourceScale, strike->strikePromise(), alloc));
                }
            }
        }
        if (!source.empty()) {
            auto [strikeSpec, strikeToSourceScale] =
                    SkStrikeSpec::MakePath(runFont, runPaint, deviceProps, scalerContextFlags);
            if (!SkScalarNearlyZero(strikeToSourceScale)) {
                sk_sp<StrikeForGPU> strike = strikeSpec.findOrCreateScopedStrike(strikeCache);
                auto acceptedBuffer = SkMakeZip(acceptedGlyphIDs, acceptedPositions);
                auto [accepted, rejected] = prepare_for_path_drawing(
                        strike.get(), source, acceptedBuffer, rejectedBuffer);
                source = rejected;
                if (creationBehavior == kAddSubRuns && !accepted.empty()) {
                    const bool isAntiAliased = subRunControl->forcePathAA() || skia_rs_gpu_text_has_some_aa(
                                    static_cast<uint8_t>(runFont.getEdging()));
                    container->fSubRuns.append(PathSubRun::Make(accepted, isAntiAliased, strikeToSourceScale,
                                                                strike->strikePromise(), alloc));
                }
            }
        }
        if (!source.empty() && !SkScalarNearlyZero(approximateDeviceTextSize)) {
            SkMatrix creationMatrix = sk_mat(skia_rs_gpu_text_condition_perspective_matrix(
                    rs_mat(&positionMatrix), rs_pt(glyphRunList.sourceBounds().center())));
            const SkSpan<const SkGlyphID> glyphs = get_glyphIDs(source);
            auto maxGlyphDimension = [&](const SkMatrix& m) {
                const SkStrikeSpec strikeSpec = SkStrikeSpec::MakeTransformMask(
                        runFont, runPaint, deviceProps, scalerContextFlags, m);
                const sk_sp<StrikeForGPU> gaugingStrike = strikeSpec.findOrCreateScopedStrike(strikeCache);
                return find_maximum_glyph_dimension(gaugingStrike.get(), glyphs);
            };
            while (skia_rs_gpu_text_reduce_creation_matrix_for_atlas(
                    rs_mat(&creationMatrix), maxGlyphDimension(creationMatrix))) {
            }
            if (skia_rs_gpu_text_valid_creation_matrix(rs_mat(&creationMatrix))) {
                SkStrikeSpec strikeSpec = SkStrikeSpec::MakeTransformMask(
                        runFont, runPaint, deviceProps, scalerContextFlags, creationMatrix);
                sk_sp<StrikeForGPU> strike = strikeSpec.findOrCreateScopedStrike(strikeCache);
                auto acceptedBuffer = SkMakeZip(acceptedPackedGlyphIDs, acceptedPositions, acceptedFormats);
                auto [accepted, rejected, creationBounds] = prepare_for_mask_drawing(
                        strike.get(), creationMatrix, source, acceptedBuffer, rejectedBuffer);
                source = rejected;
                if (creationBehavior == kAddSubRuns && !accepted.empty()) {
                    auto addGlyphsWithSameFormat = [&, bounds = creationBounds](
                                    SkZip<const SkPackedGlyphID, const SkPoint> subrun, MaskFormat format) {
                                container->fSubRuns.append(TransformedMaskSubRun::Make(subrun,
                                        container->initialPosition(), strike->strikePromise(), creationMatrix,
                                        bounds, format, alloc));
                            };
                    add_multi_mask_format(addGlyphsWithSameFormat, accepted);
                }
            }
        }
    }
    return container;
}

void SubRunContainer::draw(SkCanvas* canvas, SkPoint drawOrigin, const SkPaint& paint,
                           const SkRefCnt* subRunStorage, const AtlasDrawDelegate& atlasDelegate) const {
    for (auto& subRun : fSubRuns) { subRun.draw(canvas, drawOrigin, paint, sk_ref_sp(subRunStorage), atlasDelegate); }
}

bool SubRunContainer::canReuse(const SkPaint& paint, const SkMatrix& positionMatrix) const {
    for (const SubRun& subRun : fSubRuns) {
        if (!subRun.canReuse(paint, positionMatrix)) { return false; }
    }
    return true;
}

bool SubRunContainer::hasDirectMaskSubRuns() const {
    for (const SubRun& subRun : fSubRuns) {
        if (subRun.canDrawDirect()) { return true; }
    }
    return false;
}

// Slug.cpp
sk_sp<Slug> Slug::ConvertBlob(SkCanvas* canvas, const SkTextBlob& blob, SkPoint origin, const SkPaint& paint) {
    return canvas->convertBlobToSlug(blob, origin, paint);
}

sk_sp<SkData> Slug::serialize() const {
    SkBinaryWriteBuffer buffer({});
    this->doFlatten(buffer);
    return buffer.snapshotAsData();
}

size_t Slug::serialize(void* buffer, size_t size) const {
    SkBinaryWriteBuffer writeBuffer{buffer, size, {}};
    this->doFlatten(writeBuffer);
    return writeBuffer.usingInitialStorage() ? writeBuffer.bytesWritten() : 0u;
}

sk_sp<Slug> Slug::Deserialize(const void* data, size_t size, const SkStrikeClient* client) {
    SkReadBuffer buffer{data, size};
    SkDeserialProcs procs;
    Slug::AddDeserialProcs(&procs, client);
    buffer.setDeserialProcs(procs);
    return MakeFromBuffer(buffer);
}

void Slug::draw(SkCanvas* canvas, const SkPaint& paint) const { canvas->drawSlug(this, paint); }
// SlugImpl.cpp
SlugImpl::SlugImpl(SubRunAllocator&& alloc, gpu::SubRunContainerOwner subRuns, SkRect sourceBounds, SkPoint origin)
        : fAlloc{std::move(alloc)}
        , fSubRuns(std::move(subRuns)), fSourceBounds{sourceBounds}
        , fOrigin{origin} {}
void SlugImpl::doFlatten(SkWriteBuffer& buffer) const {
    buffer.writeRect(fSourceBounds);
    buffer.writePoint(fOrigin);
    fSubRuns->flattenAllocSizeHint(buffer);
    fSubRuns->flattenRuns(buffer);
}

sk_sp<Slug> SlugImpl::MakeFromBuffer(SkReadBuffer& buffer, const SkStrikeClient* client) {
    SkRect sourceBounds = buffer.readRect();
    SkPoint origin = buffer.readPoint();
    if (!buffer.validate(skia_rs_gpu_text_slug_valid_bounds_and_origin(rs_rect(sourceBounds), rs_pt(origin)))) {
        return nullptr;
    }
    int allocSizeHint = gpu::SubRunContainer::AllocSizeHintFromBuffer(buffer);
    auto [initializer, _, alloc] = SubRunAllocator::AllocateClassMemoryAndArena<SlugImpl>(allocSizeHint);
    gpu::SubRunContainerOwner container = gpu::SubRunContainer::MakeFromBufferInAlloc(buffer, client, &alloc);
    if (!buffer.isValid()) { return nullptr; }
    return sk_sp<SlugImpl>(initializer.initialize(std::move(alloc), std::move(container), sourceBounds, origin));
}

bool SlugImpl::canDraw(const SkMatrix& drawMatrix, bool supportBilerpAtlas) const {
    return skia_rs_gpu_text_slug_can_draw(rs_mat(&this->initialPositionMatrix()), rs_mat(&drawMatrix),
                                          rs_pt(fOrigin), fSubRuns->hasDirectMaskSubRuns(), supportBilerpAtlas);
}

sk_sp<SlugImpl> SlugImpl::Make(const SkMatrix& viewMatrix, const sktext::GlyphRunList& glyphRunList,
                               const SkPaint& paint, SkStrikeDeviceInfo strikeDeviceInfo,
                               sktext::StrikeForGPUCacheInterface* strikeCache) {
    const SkRect srcBounds = glyphRunList.sourceBounds();
    const SkPoint origin = glyphRunList.origin();
    auto val = skia_rs_gpu_text_slug_validate_make(rs_mat(&viewMatrix), rs_rect(srcBounds), rs_pt(origin));
    if (!val.valid) { return nullptr; }
    size_t subRunSizeHint = gpu::SubRunContainer::EstimateAllocSize(glyphRunList);
    auto [initializer, _, alloc] = SubRunAllocator::AllocateClassMemoryAndArena<SlugImpl>(subRunSizeHint);
    auto subRuns = gpu::SubRunContainer::MakeInAlloc(glyphRunList, sk_mat(val.position_matrix), paint,
                                                     strikeDeviceInfo, strikeCache, &alloc,
                                                     gpu::SubRunContainer::kAddSubRuns, "Make Slug");
    sk_sp<SlugImpl> slug = sk_sp<SlugImpl>(
            initializer.initialize(std::move(alloc), std::move(subRuns), srcBounds, origin));
    if (slug->fSubRuns->isEmpty()) { return nullptr; }
    return slug;
}

void Slug::AddDeserialProcs(SkDeserialProcs* procs, const SkStrikeClient* client) {
    SkASSERT(procs);
    procs->fSlugCtx = const_cast<SkStrikeClient*>(client);
    procs->fSlugProc = [](SkReadBuffer& buffer, void* ctx) -> sk_sp<Slug> {
        auto client = static_cast<const SkStrikeClient*>(ctx);
        return SlugImpl::MakeFromBuffer(buffer, client);
    };
}

// TextBlob.cpp
auto TextBlob::Key::Make(const GlyphRunList& glyphRunList, const SkPaint& paint, const SkMatrix& drawMatrix,
                         const SkStrikeDeviceInfo& strikeDevice) -> std::tuple<bool, Key> {
    SkASSERT(strikeDevice.fSubRunControl != nullptr);
    SkMaskFilterBase::BlurRec blurRec;
    const SkMaskFilter* maskFilter = paint.getMaskFilter();
    const bool isBlur = maskFilter != nullptr && as_MFB(maskFilter)->asABlur(&blurRec);
    bool canCache = skia_rs_gpu_text_blob_can_cache(
            glyphRunList.canCache(), paint.getPathEffect() != nullptr, maskFilter != nullptr, isBlur);
    TextBlob::Key key;
    if (canCache) {
        bool hasLCD = glyphRunList.anyRunsLCD();
        SkPixelGeometry pixelGeometry = hasLCD ? strikeDevice.fSurfaceProps.pixelGeometry() : kUnknown_SkPixelGeometry;
        SkColor canonicalColor = skia_rs_gpu_text_blob_compute_canonical_color(
                SkPaintPriv::ComputeLuminanceColor(paint), hasLCD);
        key.fPixelGeometry = pixelGeometry;
        key.fUniqueID = glyphRunList.uniqueID();
        key.fStyle = paint.getStyle();
        if (key.fStyle != SkPaint::kFill_Style) {
            key.fFrameWidth = paint.getStrokeWidth();
            key.fMiterLimit = paint.getStrokeMiter();
            key.fJoin = paint.getStrokeJoin();
        }
        key.fHasBlur = maskFilter != nullptr;
        if (key.fHasBlur) { key.fBlurRec = blurRec; }
        key.fCanonicalColor = canonicalColor;
        key.fScalerContextFlags = SkTo<uint32_t>(strikeDevice.fScalerContextFlags);
        key.fHasSomeDirectSubRuns = false;
        SkPoint glyphRunListLocation = glyphRunList.sourceBoundsWithOrigin().center();
        for (auto& run : glyphRunList) {
            SkScalar approximateDeviceTextSize = SkFontPriv::ApproximateTransformedTextSize(
                    run.font(), drawMatrix, glyphRunListLocation);
            key.fHasSomeDirectSubRuns |= strikeDevice.fSubRunControl->isDirect(
                    approximateDeviceTextSize, paint, drawMatrix);
        }
        key.fPositionMatrix = sk_mat(skia_rs_gpu_text_blob_make_key_position_matrix(
                rs_mat(&drawMatrix), key.fHasSomeDirectSubRuns));
    }
    return {canCache, key};
}

bool TextBlob::Key::operator==(const TextBlob::Key& that) const {
    FfiTextBlobKey a = to_rs_text_blob_key(*this);
    FfiTextBlobKey b = to_rs_text_blob_key(that);
    return skia_rs_gpu_text_blob_keys_equal(&a, &b);
}

void TextBlob::operator delete(void* p) { ::operator delete(p); }
void* TextBlob::operator new(size_t) { SK_ABORT("All blobs are created by placement new."); }
void* TextBlob::operator new(size_t, void* p) { return p; }
TextBlob::~TextBlob() = default;
sk_sp<TextBlob> TextBlob::Make(const GlyphRunList& glyphRunList, const SkPaint& paint,
                               const SkMatrix& positionMatrix, SkStrikeDeviceInfo strikeDeviceInfo,
                               StrikeForGPUCacheInterface* strikeCache) {
    size_t subRunSizeHint = SubRunContainer::EstimateAllocSize(glyphRunList);
    auto [initializer, totalMemoryAllocated, alloc] =
            SubRunAllocator::AllocateClassMemoryAndArena<TextBlob>(subRunSizeHint);
    auto container = SubRunContainer::MakeInAlloc(glyphRunList, positionMatrix, paint, strikeDeviceInfo,
                                                  strikeCache, &alloc, SubRunContainer::kAddSubRuns, "TextBlob");
    SkColor initialLuminance = SkPaintPriv::ComputeLuminanceColor(paint);
    sk_sp<TextBlob> blob = sk_sp<TextBlob>(initializer.initialize(
            std::move(alloc), std::move(container), totalMemoryAllocated, initialLuminance));
    return blob;
}

void TextBlob::addKey(const Key& key) { fKey = key; }
bool TextBlob::canReuse(const SkPaint& paint, const SkMatrix& positionMatrix) const {
    const uint32_t paintLuminance = (fKey.fCanonicalColor == SK_ColorTRANSPARENT)
                    ? SkPaintPriv::ComputeLuminanceColor(paint) : fInitialLuminance;
    if (!skia_rs_gpu_text_blob_can_reuse_preamble(fSubRuns->isEmpty(), rs_mat(&fSubRuns->initialPosition()),
                                                  rs_mat(&positionMatrix), fKey.fCanonicalColor, fInitialLuminance,
                                                  paintLuminance)) { return false; }
    return fSubRuns->canReuse(paint, positionMatrix);
}

const TextBlob::Key& TextBlob::key() const { return fKey; }
void TextBlob::draw(SkCanvas* canvas, SkPoint drawOrigin, const SkPaint& paint,
                    const AtlasDrawDelegate& atlasDelegate) {
    fSubRuns->draw(canvas, drawOrigin, paint, this, atlasDelegate);
}

TextBlob::TextBlob(SubRunAllocator&& alloc, SubRunContainerOwner subRuns, int totalMemorySize,
                   SkColor initialLuminance) : fAlloc{std::move(alloc)}
        , fSubRuns{std::move(subRuns)}
        , fSize(totalMemorySize), fInitialLuminance{initialLuminance} {}
sk_sp<Slug> MakeSlug(const SkMatrix& drawMatrix, const sktext::GlyphRunList& glyphRunList, const SkPaint& paint,
                     SkStrikeDeviceInfo strikeDeviceInfo, sktext::StrikeForGPUCacheInterface* strikeCache) {
    return SlugImpl::Make(drawMatrix, glyphRunList, paint, strikeDeviceInfo, strikeCache);
}

// TextBlobRedrawCoordinator.cpp
static inline bool SkShouldPostMessageToBus(
        const TextBlobRedrawCoordinator::PurgeBlobMessage& msg, uint32_t msgBusUniqueID) {
    return skia_rs_gpu_text_coordinator_should_post_purge(msg.fContextID, msgBusUniqueID);
}

TextBlobRedrawCoordinator::TextBlobRedrawCoordinator(uint32_t messageBusID) : fSizeBudget(kDefaultBudget)
        , fMessageBusID(messageBusID), fPurgeBlobInbox(messageBusID) {}
void TextBlobRedrawCoordinator::drawGlyphRunList(SkCanvas* canvas, const SkMatrix& viewMatrix,
                                                 const sktext::GlyphRunList& glyphRunList, const SkPaint& paint,
                                                 SkStrikeDeviceInfo strikeDeviceInfo,
                                                 const AtlasDrawDelegate& atlasDelegate) {
    sk_sp<TextBlob> blob = this->findOrCreateBlob(viewMatrix, glyphRunList, paint, strikeDeviceInfo);
    blob->draw(canvas, glyphRunList.origin(), paint, atlasDelegate);
}

sk_sp<TextBlob> TextBlobRedrawCoordinator::findOrCreateBlob(const SkMatrix& viewMatrix,
                                                            const GlyphRunList& glyphRunList, const SkPaint& paint,
                                                            SkStrikeDeviceInfo strikeDeviceInfo) {
    SkMatrix positionMatrix = sk_mat(skia_rs_gpu_text_coordinator_position_matrix(
            rs_mat(&viewMatrix), rs_pt(glyphRunList.origin())));
    auto [canCache, key] = TextBlob::Key::Make(glyphRunList, paint, positionMatrix, strikeDeviceInfo);
    sk_sp<TextBlob> blob;
    if (canCache) { blob = this->find(key); }
    if (blob == nullptr || !blob->canReuse(paint, positionMatrix)) {
        if (blob != nullptr) { this->remove(blob.get()); }
        blob = TextBlob::Make(glyphRunList, paint, positionMatrix, strikeDeviceInfo,
                              SkStrikeCache::GlobalStrikeCache());
        if (canCache) {
            blob->addKey(key);
            blob = this->addOrReturnExisting(glyphRunList, blob);
        }
    }
    return blob;
}

static void post_purge_blob_message(uint32_t blobID, uint32_t cacheID) {
    using PurgeBlobMessage = TextBlobRedrawCoordinator::PurgeBlobMessage;
    SkASSERT(blobID != SK_InvalidGenID);
    SkMessageBus<PurgeBlobMessage, uint32_t>::Post(PurgeBlobMessage(blobID, cacheID));
}

sk_sp<TextBlob> TextBlobRedrawCoordinator::addOrReturnExisting(const GlyphRunList& glyphRunList, sk_sp<TextBlob> blob) {
    SkAutoSpinlock lock{fSpinLock};
    blob = this->internalAdd(std::move(blob));
    glyphRunList.temporaryShuntBlobNotifyAddedToCache(fMessageBusID, post_purge_blob_message);
    return blob;
}

sk_sp<TextBlob> TextBlobRedrawCoordinator::find(const TextBlob::Key& key) {
    SkAutoSpinlock lock{fSpinLock};
    const BlobIDCacheEntry* idEntry = fBlobIDCache.find(key.fUniqueID);
    if (idEntry == nullptr) { return nullptr; }
    sk_sp<TextBlob> blob = idEntry->find(key);
    TextBlob* blobPtr = blob.get();
    if (blobPtr != nullptr && blobPtr != fBlobList.head()) {
        fBlobList.remove(blobPtr);
        fBlobList.addToHead(blobPtr);
    }
    return blob;
}

void TextBlobRedrawCoordinator::remove(TextBlob* blob) {
    SkAutoSpinlock lock{fSpinLock};
    this->internalRemove(blob);
}

void TextBlobRedrawCoordinator::internalRemove(TextBlob* blob) {
    auto id = blob->key().fUniqueID;
    auto* idEntry = fBlobIDCache.find(id);
    if (idEntry != nullptr) {
        sk_sp<TextBlob> stillExists = idEntry->find(blob->key());
        if (blob == stillExists.get()) {
            fCurrentSize -= blob->size();
            fBlobList.remove(blob);
            idEntry->removeBlob(blob);
            if (idEntry->fBlobs.empty()) { fBlobIDCache.remove(id); }
        }
    }
}

void TextBlobRedrawCoordinator::freeAll() {
    SkAutoSpinlock lock{fSpinLock};
    fBlobIDCache.reset();
    fBlobList.reset();
    fCurrentSize = 0;
}

void TextBlobRedrawCoordinator::purgeStaleBlobs() {
    SkAutoSpinlock lock{fSpinLock};
    this->internalPurgeStaleBlobs();
}

void TextBlobRedrawCoordinator::internalPurgeStaleBlobs() {
    TArray<PurgeBlobMessage> msgs;
    fPurgeBlobInbox.poll(&msgs);
    for (const auto& msg : msgs) {
        auto* idEntry = fBlobIDCache.find(msg.fBlobID);
        if (!idEntry) { continue; }
        for (const auto& blob : idEntry->fBlobs) {
            fCurrentSize -= blob->size();
            fBlobList.remove(blob.get());
        }
        fBlobIDCache.remove(msg.fBlobID);
    }
}

size_t TextBlobRedrawCoordinator::usedBytes() const {
    SkAutoSpinlock lock{fSpinLock};
    return fCurrentSize;
}

bool TextBlobRedrawCoordinator::isOverBudget() const {
    SkAutoSpinlock lock{fSpinLock};
    return fCurrentSize > fSizeBudget;
}

void TextBlobRedrawCoordinator::internalCheckPurge(TextBlob* blob) {
    this->internalPurgeStaleBlobs();
    if (fCurrentSize > fSizeBudget) {
        TextBlobList::Iter iter;
        iter.init(fBlobList, TextBlobList::Iter::kTail_IterStart);
        TextBlob* lruBlob = nullptr;
        while ((lruBlob = iter.get()) != nullptr && skia_rs_gpu_text_coordinator_should_evict_lru(fCurrentSize,
                       fSizeBudget, reinterpret_cast<size_t>(lruBlob), reinterpret_cast<size_t>(blob))) {
            iter.prev();
            this->internalRemove(lruBlob);
        }
#ifdef SPEW_BUDGET_MESSAGE
        if (fCurrentSize > fSizeBudget) { SkDebugf("Single textblob is larger than our whole budget"); }
#endif
    }
}

sk_sp<TextBlob> TextBlobRedrawCoordinator::internalAdd(sk_sp<TextBlob> blob) {
    auto id = blob->key().fUniqueID;
    auto* idEntry = fBlobIDCache.find(id);
    if (!idEntry) { idEntry = fBlobIDCache.set(id, BlobIDCacheEntry(id)); }
    if (sk_sp<TextBlob> alreadyIn = idEntry->find(blob->key()); alreadyIn) {
        blob = std::move(alreadyIn);
    } else {
        fBlobList.addToHead(blob.get());
        fCurrentSize += blob->size();
        idEntry->addBlob(blob);
    }
    this->internalCheckPurge(blob.get());
    return blob;
}

TextBlobRedrawCoordinator::BlobIDCacheEntry::BlobIDCacheEntry() : fID(SK_InvalidGenID) {}
TextBlobRedrawCoordinator::BlobIDCacheEntry::BlobIDCacheEntry(uint32_t id) : fID(id) {}
uint32_t TextBlobRedrawCoordinator::BlobIDCacheEntry::GetKey(
        const TextBlobRedrawCoordinator::BlobIDCacheEntry& entry) { return entry.fID; }
void TextBlobRedrawCoordinator::BlobIDCacheEntry::addBlob(sk_sp<TextBlob> blob) {
    SkASSERT(blob);
    SkASSERT(blob->key().fUniqueID == fID);
    SkASSERT(!this->find(blob->key()));
    fBlobs.emplace_back(std::move(blob));
}

void TextBlobRedrawCoordinator::BlobIDCacheEntry::removeBlob(TextBlob* blob) {
    SkASSERT(blob);
    SkASSERT(blob->key().fUniqueID == fID);
    auto index = this->findBlobIndex(blob->key());
    SkASSERT(index >= 0);
    fBlobs.removeShuffle(index);
}

sk_sp<TextBlob> TextBlobRedrawCoordinator::BlobIDCacheEntry::find(const TextBlob::Key& key) const {
    auto index = this->findBlobIndex(key);
    return index < 0 ? nullptr : fBlobs[index];
}

int TextBlobRedrawCoordinator::BlobIDCacheEntry::findBlobIndex(const TextBlob::Key& key) const {
    for (int i = 0; i < fBlobs.size(); ++i) {
        if (fBlobs[i]->key() == key) { return i; }
    }
    return -1;
}
}  // namespace sktext::gpu
