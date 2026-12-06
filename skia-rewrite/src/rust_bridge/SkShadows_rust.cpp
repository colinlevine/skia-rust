/*
 * Safe Rust bridge for:
 *   src/utils/SkShadowTessellator.cpp, SkShadowUtils.cpp
 * (Phase 1 Layer 4.3 skia-rs-effects, GN target :skia).
 */

#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkBlurTypes.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkM44.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkTypes.h"
#include "include/core/SkVertices.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkIDChangeListener.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/utils/SkShadowUtils.h"
#include "src/core/SkBlurMask.h"
#include "src/core/SkColorFilterPriv.h"
#include "src/core/SkDevice.h"
#include "src/core/SkDrawShadowInfo.h"
#include "src/core/SkGeometry.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRandom.h"
#include "src/core/SkResourceCache.h"
#include "src/core/SkVerticesPriv.h"
#include "src/rust_bridge/gen/skia_rs_effects.h"
#include "src/utils/SkPolyUtils.h"

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
#include "src/utils/SkShadowTessellator.h"
#endif

#if defined(SK_GANESH)
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/geometry/GrPathUtils.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#endif

#include <array>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <memory>
#include <new>
#include <utility>

using namespace skia_private;
class SkRRect;

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkPoint3) == sizeof(Point3));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkDrawShadowRec) == 40);
static_assert(sizeof(FfiSpotFactoryParams) == 20);

namespace {
#ifndef SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
#define SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
inline const Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_as_pt_const_SkPoint_67154f
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_as_pt_const_SkPoint_67154f
inline const SkiaRsPoint* as_pt(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_as_pt_SkPoint_4b364e
#define SKIA_RS_U_SkiaRsPoint_anonymous_as_pt_SkPoint_4b364e
inline SkiaRsPoint* as_pt(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_to_pt_SkPoint_2be6dd
#define SKIA_RS_U_SkiaRsPoint_anonymous_to_pt_SkPoint_2be6dd
inline SkiaRsPoint to_pt(SkPoint p) { return std::bit_cast<SkiaRsPoint>(p); }
#endif
#ifndef SKIA_RS_U_SkPoint_anonymous_from_pt_SkiaRsPoint_0de337
#define SKIA_RS_U_SkPoint_anonymous_from_pt_SkiaRsPoint_0de337
inline SkPoint from_pt(SkiaRsPoint p) { return std::bit_cast<SkPoint>(p); }
#endif
#ifndef SKIA_RS_U_Point3_anonymous_to_p3_SkPoint3_aabde7
#define SKIA_RS_U_Point3_anonymous_to_p3_SkPoint3_aabde7
inline Point3 to_p3(SkPoint3 p) { return std::bit_cast<Point3>(p); }
#endif
#ifndef SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
#define SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
inline Rect to_rect(SkRect r) { return std::bit_cast<Rect>(r); }
#endif
inline DrawShadowRec* as_rec(SkDrawShadowRec* r) { return reinterpret_cast<DrawShadowRec*>(r); }
inline const DrawShadowRec* as_rec(const SkDrawShadowRec* r) { return reinterpret_cast<const DrawShadowRec*>(r); }

static SkPaint make_shadow_paint(SkColor color) {
    SkPaint paint;
    paint.setColorFilter(SkColorFilters::Blend(color, SkBlendMode::kModulate)
                                 ->makeComposed(SkColorFilterPriv::MakeGaussian()));
    return paint;
}
}  // namespace

// ============================================================================
// SkShadowTessellator
// ============================================================================

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)

namespace {
#if defined(SK_GANESH)
static constexpr SkScalar kQuadTolerance = 0.2f, kCubicTolerance = 0.2f;
static constexpr SkScalar kQuadToleranceSqd = kQuadTolerance * kQuadTolerance;
static constexpr SkScalar kCubicToleranceSqd = kCubicTolerance * kCubicTolerance;
#endif
static constexpr SkScalar kConicTolerance = 0.25f;

class RustShadowTessellatorHelper {
public:
    RustShadowTessellatorHelper() : fState(skia_rs_shadow_poly_state_new()) {}
    ~RustShadowTessellatorHelper() { skia_rs_shadow_poly_state_free(fState); }
    ShadowPolygonState* state() const { return fState; }

    void handleLine(const SkPoint& p) { skia_rs_shadow_poly_state_handle_line(fState, to_pt(p)); }
    void handleLine(const SkMatrix& m, SkPoint* p) { *p = m.mapPoint(*p); handleLine(*p); }

    void handleQuad(const SkPoint pts[3]) {
#if defined(SK_GANESH)
        if (SkScalarNearlyZero((pts[1] - pts[0]).cross(pts[2] - pts[0]))) return;
        int maxCount = GrPathUtils::quadraticPointCount(pts, kQuadTolerance);
        fPointBuffer.resize(maxCount);
        SkPoint* target = fPointBuffer.begin();
        int count = GrPathUtils::generateQuadraticPoints(
                pts[0], pts[1], pts[2], kQuadToleranceSqd, &target, maxCount);
        for (int i = 0; i < count; ++i) handleLine(fPointBuffer[i]);
#else
        handleLine(pts[1]); handleLine(pts[2]);
#endif
    }
    void handleQuad(const SkMatrix& m, SkPoint pts[3]) { m.mapPoints({pts, 3}); handleQuad(pts); }

    void handleCubic(const SkMatrix& m, SkPoint pts[4]) {
        m.mapPoints({pts, 4});
#if defined(SK_GANESH)
        int maxCount = GrPathUtils::cubicPointCount(pts, kCubicTolerance);
        fPointBuffer.resize(maxCount);
        SkPoint* target = fPointBuffer.begin();
        int count = GrPathUtils::generateCubicPoints(
                pts[0], pts[1], pts[2], pts[3], kCubicToleranceSqd, &target, maxCount);
        for (int i = 0; i < count; ++i) handleLine(fPointBuffer[i]);
#else
        handleLine(pts[1]); handleLine(pts[2]); handleLine(pts[3]);
#endif
    }

    void handleConic(const SkMatrix& m, SkPoint pts[3], SkScalar w) {
        if (m.hasPerspective()) w = SkConic::TransformW(pts, w, m);
        m.mapPoints({pts, 3});
        SkAutoConicToQuads quadder;
        const SkPoint* quads = quadder.computeQuads(pts, w, kConicTolerance);
        SkPoint lastPoint = *(quads++);
        int count = quadder.countQuads();
        for (int i = 0; i < count; ++i) {
            SkPoint q[3] = {lastPoint, quads[0], (i == count - 1) ? pts[2] : quads[1]};
            handleQuad(q);
            lastPoint = q[2];
            quads += 2;
        }
    }

    sk_sp<SkVertices> buildVertices(const SkRect& pathBounds, float inset, float outset,
                                    bool transparent, bool doClip) {
        const SkiaRsPoint *rsPathPts = nullptr, *rsClipPts = nullptr;
        size_t pathLen = 0, clipLen = 0;
        SkPoint centroid = {0, 0};
        float area = 0.0f, direction = 1.0f;
        bool isConvex = true;
        skia_rs_shadow_poly_state_info(fState, &rsPathPts, &pathLen, &rsClipPts, &clipLen,
                                       as_pt(&centroid), &area, &isConvex, &direction);
        if ((doClip && clipLen < 3) || pathLen < 3 || !SkIsFinite(area)) {
            return SkVertices::MakeCopy(SkVertices::kTriangles_VertexMode, 0, nullptr, nullptr, nullptr, 0, nullptr);
        }
        const auto* pathPts = reinterpret_cast<const SkPoint*>(rsPathPts);

        if (isConvex) {
            float adjInset = inset;
            uint32_t umbraColor = SK_ColorBLACK;
            skia_rs_shadow_convex_prepare_inset(rsPathPts, pathLen, to_pt(centroid), inset, &adjInset, &umbraColor);
            SkTDArray<SkPoint> insetPolygon;
            bool validUmbra = !(adjInset > SK_ScalarNearlyZero) ||
                              SkInsetConvexPolygon(pathPts, static_cast<int>(pathLen), adjInset, &insetPolygon);
            const SkiaRsPoint* umbraPtr = (adjInset > SK_ScalarNearlyZero) ? as_pt(insetPolygon.begin()) : rsPathPts;
            const size_t umbraLen = (adjInset > SK_ScalarNearlyZero) ? static_cast<size_t>(insetPolygon.size()) : pathLen;
            ShadowMesh* mesh = skia_rs_shadow_build_convex_mesh(
                    rsPathPts, pathLen, umbraPtr, umbraLen, validUmbra, rsClipPts, clipLen,
                    to_pt(centroid), direction, outset, umbraColor, transparent, doClip);
            if (!mesh) return nullptr;
            const SkiaRsPoint* pos = nullptr;
            const uint32_t* colors = nullptr;
            const uint16_t* indices = nullptr;
            size_t vertCount = 0, indexCount = 0;
            skia_rs_shadow_mesh_extract(mesh, &pos, &colors, &vertCount, &indices, &indexCount, nullptr, nullptr);
            auto result = SkVertices::MakeCopy(SkVertices::kTriangles_VertexMode, static_cast<int>(vertCount),
                                               reinterpret_cast<const SkPoint*>(pos), nullptr, colors,
                                               static_cast<int>(indexCount), indices);
            skia_rs_shadow_mesh_free(mesh);
            return result;
        }

        if (!SkIsSimplePolygon(pathPts, static_cast<int>(pathLen))) return nullptr;
        float clampedInset = skia_rs_shadow_concave_clamp_inset(inset, to_rect(pathBounds));
        SkTDArray<SkPoint> umbraPoly, penumbraPoly;
        SkTDArray<int> umbraIdx, penumbraIdx;
        umbraIdx.reserve(static_cast<int>(pathLen));
        if (!SkOffsetSimplePolygon(pathPts, static_cast<int>(pathLen), pathBounds, clampedInset, &umbraPoly, &umbraIdx)) {
            return nullptr;
        }
        penumbraPoly.reserve(umbraPoly.size());
        penumbraIdx.reserve(umbraPoly.size());
        if (!SkOffsetSimplePolygon(pathPts, static_cast<int>(pathLen), pathBounds, -outset, &penumbraPoly, &penumbraIdx) ||
            umbraPoly.empty() || penumbraPoly.empty()) {
            return nullptr;
        }
        ShadowMesh* mesh = skia_rs_shadow_stitch_concave_rings(
                pathLen, as_pt(umbraPoly.begin()), static_cast<size_t>(umbraPoly.size()), umbraIdx.begin(),
                as_pt(penumbraPoly.begin()), static_cast<size_t>(penumbraPoly.size()), penumbraIdx.begin());
        if (!mesh) return nullptr;
        const SkiaRsPoint* pos = nullptr;
        const uint32_t* colors = nullptr;
        const uint16_t *indices = nullptr, *indexMap = nullptr;
        size_t vertCount = 0, indexCount = 0, indexMapLen = 0;
        skia_rs_shadow_mesh_extract(mesh, &pos, &colors, &vertCount, &indices, &indexCount, &indexMap, &indexMapLen);

        sk_sp<SkVertices> result;
        if (transparent) {
            SkTDArray<uint16_t> allIndices;
            allIndices.reserve(static_cast<int>(indexCount) + 3 * umbraPoly.size());
            allIndices.append(static_cast<int>(indexCount), indices);
            AutoSTMalloc<64, uint16_t> mutMap(indexMapLen);
            if (indexMapLen > 0) memcpy(mutMap.get(), indexMap, indexMapLen * sizeof(uint16_t));
            SkTriangulateSimplePolygon(umbraPoly.begin(), mutMap.get(), umbraPoly.size(), &allIndices);
            result = SkVertices::MakeCopy(SkVertices::kTriangles_VertexMode, static_cast<int>(vertCount),
                                          reinterpret_cast<const SkPoint*>(pos), nullptr, colors,
                                          allIndices.size(), allIndices.begin());
        } else {
            result = SkVertices::MakeCopy(SkVertices::kTriangles_VertexMode, static_cast<int>(vertCount),
                                          reinterpret_cast<const SkPoint*>(pos), nullptr, colors,
                                          static_cast<int>(indexCount), indices);
        }
        skia_rs_shadow_mesh_free(mesh);
        return result;
    }

private:
    ShadowPolygonState* fState;
    SkTDArray<SkPoint> fPointBuffer;
};
}  // namespace

sk_sp<SkVertices> SkShadowTessellator::MakeAmbient(const SkPath& path, const SkMatrix& ctm,
                                                   const SkPoint3& zPlane, bool transparent) {
    const SkRect bounds = path.getBounds();
    if (!skia_rs_shadow_validate_ambient_args(to_rect(bounds), as_mat(&ctm), to_p3(zPlane))) return nullptr;
    float inset = 0.0f, outset = 0.0f;
    skia_rs_shadow_ambient_inset_outset(to_p3(zPlane), to_rect(bounds), &inset, &outset);

    RustShadowTessellatorHelper helper;
    SkPath::Iter iter(path, true);
    bool verbSeen = false, closeSeen = false;
    while (auto rec = iter.next()) {
        if (closeSeen) return nullptr;
        SkPoint pts[4];
        for (size_t i = 0; i < rec->fPoints.size(); ++i) pts[i] = rec->fPoints[i];
        switch (rec->fVerb) {
            case SkPathVerb::kLine:  helper.handleLine(ctm, &pts[1]); break;
            case SkPathVerb::kQuad:  helper.handleQuad(ctm, pts); break;
            case SkPathVerb::kCubic: helper.handleCubic(ctm, pts); break;
            case SkPathVerb::kConic: helper.handleConic(ctm, pts, rec->conicWeight()); break;
            case SkPathVerb::kMove:  if (verbSeen) return nullptr; break;
            case SkPathVerb::kClose: closeSeen = true; break;
        }
        verbSeen = true;
    }
    skia_rs_shadow_poly_state_finish(helper.state());
    return helper.buildVertices(bounds, inset, outset, transparent, false);
}

sk_sp<SkVertices> SkShadowTessellator::MakeSpot(const SkPath& path, const SkMatrix& ctm,
                                                const SkPoint3& zPlane, const SkPoint3& lightPos,
                                                SkScalar lightRadius, bool transparent, bool directional) {
    const SkRect bounds = path.getBounds();
    if (!skia_rs_shadow_validate_spot_args(to_rect(bounds), as_mat(&ctm), to_p3(zPlane),
                                           to_p3(lightPos), lightRadius)) {
        return nullptr;
    }
    SkMatrix shadowTransform;
    SkScalar outset;
    if (!SkDrawShadowMetrics::GetSpotShadowTransform(lightPos, lightRadius, ctm, zPlane, bounds,
                                                     directional, &shadowTransform, &outset)) {
        return nullptr;
    }

    RustShadowTessellatorHelper helper;
    SkPath::Iter iter(path, true);
    SkPoint clipPts[4];
    bool closeSeen = false, verbSeen = false;
    while (auto rec = iter.next()) {
        if (closeSeen) return nullptr;
        SkPoint pts[4];
        for (size_t i = 0; i < rec->fPoints.size(); ++i) pts[i] = rec->fPoints[i];
        switch (rec->fVerb) {
            case SkPathVerb::kLine:
                skia_rs_shadow_poly_state_add_to_clip(helper.state(), to_pt(ctm.mapPoint(pts[1])));
                helper.handleLine(shadowTransform, &pts[1]);
                break;
            case SkPathVerb::kQuad:
                ctm.mapPoints({clipPts, 3}, {pts, 3});
                skia_rs_shadow_poly_state_add_to_clip(
                        helper.state(),
                        skia_rs_shadow_spot_clip_quad_mid(to_pt(clipPts[0]), to_pt(clipPts[1]), to_pt(clipPts[2])));
                skia_rs_shadow_poly_state_add_to_clip(helper.state(), to_pt(clipPts[2]));
                helper.handleQuad(shadowTransform, pts);
                break;
            case SkPathVerb::kConic: {
                ctm.mapPoints({clipPts, 3}, {pts, 3});
                const float w = rec->conicWeight();
                skia_rs_shadow_poly_state_add_to_clip(
                        helper.state(),
                        skia_rs_shadow_spot_clip_conic_mid(to_pt(clipPts[0]), to_pt(clipPts[1]), to_pt(clipPts[2]), w));
                skia_rs_shadow_poly_state_add_to_clip(helper.state(), to_pt(clipPts[2]));
                helper.handleConic(shadowTransform, pts, w);
            } break;
            case SkPathVerb::kCubic: {
                ctm.mapPoints({clipPts, 4}, {pts, 4});
                SkiaRsPoint mids[2];
                skia_rs_shadow_spot_clip_cubic_mids(
                        to_pt(clipPts[0]), to_pt(clipPts[1]), to_pt(clipPts[2]), to_pt(clipPts[3]), mids);
                skia_rs_shadow_poly_state_add_to_clip(helper.state(), mids[0]);
                skia_rs_shadow_poly_state_add_to_clip(helper.state(), mids[1]);
                skia_rs_shadow_poly_state_add_to_clip(helper.state(), to_pt(clipPts[3]));
                helper.handleCubic(shadowTransform, pts);
            } break;
            case SkPathVerb::kMove:  if (verbSeen) return nullptr; break;
            case SkPathVerb::kClose: closeSeen = true; break;
        }
        verbSeen = true;
    }
    skia_rs_shadow_poly_state_finish(helper.state());
    return helper.buildVertices(bounds, outset, outset, transparent, true);
}

#endif  // !defined(SK_ENABLE_OPTIMIZE_SIZE)

// ============================================================================
// SkShadowUtils
// ============================================================================

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
namespace {
constexpr uint64_t kShadowCacheSharedID = 0x2020776f64616873llu;

struct AmbientVerticesFactory {
    SkScalar fOccluderHeight = SK_ScalarNaN;
    bool fTransparent;
    SkVector fOffset;

    bool isCompatible(const AmbientVerticesFactory& that, SkVector* translate) const {
        if (fOccluderHeight != that.fOccluderHeight || fTransparent != that.fTransparent) return false;
        *translate = that.fOffset;
        return true;
    }
    sk_sp<SkVertices> makeVertices(const SkPath& path, const SkMatrix& ctm, SkVector* translate) const {
        SkMatrix noTrans(ctm);
        if (!ctm.hasPerspective()) { noTrans[SkMatrix::kMTransX] = noTrans[SkMatrix::kMTransY] = 0; }
        *translate = fOffset;
        return SkShadowTessellator::MakeAmbient(path, noTrans, {0, 0, fOccluderHeight}, fTransparent);
    }
};

struct SpotVerticesFactory {
    enum class OccluderType {
        kPointTransparent = 0, kPointOpaquePartialUmbra = 1, kPointOpaqueNoUmbra = 2,
        kDirectional = 3, kDirectionalTransparent = 4,
    };
    SkVector fOffset;
    SkPoint fLocalCenter;
    SkScalar fOccluderHeight = SK_ScalarNaN;
    SkPoint3 fDevLightPos;
    SkScalar fLightRadius;
    OccluderType fOccluderType;

    bool isCompatible(const SpotVerticesFactory& that, SkVector* translate) const {
        if (fOccluderHeight != that.fOccluderHeight || fDevLightPos.fZ != that.fDevLightPos.fZ ||
            fLightRadius != that.fLightRadius || fOccluderType != that.fOccluderType) return false;
        switch (fOccluderType) {
            case OccluderType::kPointTransparent:
            case OccluderType::kPointOpaqueNoUmbra: *translate = that.fOffset; return true;
            case OccluderType::kPointOpaquePartialUmbra:
                if (fOffset == that.fOffset) { translate->set(0, 0); return true; }
                return false;
            case OccluderType::kDirectional:
            case OccluderType::kDirectionalTransparent: *translate = that.fOffset - fOffset; return true;
        }
        SK_ABORT("Uninitialized occluder type?");
    }

    sk_sp<SkVertices> makeVertices(const SkPath& path, const SkMatrix& ctm, SkVector* translate) const {
        bool transparent = fOccluderType == OccluderType::kPointTransparent ||
                           fOccluderType == OccluderType::kDirectionalTransparent;
        bool directional = fOccluderType == OccluderType::kDirectional ||
                           fOccluderType == OccluderType::kDirectionalTransparent;
        SkPoint3 zParams = {0, 0, fOccluderHeight};
        if (directional || ctm.hasPerspective() || fOccluderType == OccluderType::kPointOpaquePartialUmbra) {
            translate->set(0, 0);
            return SkShadowTessellator::MakeSpot(path, ctm, zParams, fDevLightPos, fLightRadius, transparent, directional);
        }
        SkMatrix noTrans(ctm);
        noTrans[SkMatrix::kMTransX] = noTrans[SkMatrix::kMTransY] = 0;
        SkPoint devCenter = noTrans.mapPoint(fLocalCenter);
        *translate = fOffset;
        return SkShadowTessellator::MakeSpot(path, noTrans, zParams, {devCenter.fX, devCenter.fY, fDevLightPos.fZ},
                                             fLightRadius, transparent, false);
    }
};

class CachedTessellations : public SkRefCnt {
public:
    size_t size() const { return fAmbientSet.size() + fSpotSet.size(); }
    sk_sp<SkVertices> find(const AmbientVerticesFactory& a, const SkMatrix& m, SkVector* t) const { return fAmbientSet.find(a, m, t); }
    sk_sp<SkVertices> add(const SkPath& p, const AmbientVerticesFactory& a, const SkMatrix& m, SkVector* t) { return fAmbientSet.add(p, a, m, t); }
    sk_sp<SkVertices> find(const SpotVerticesFactory& s, const SkMatrix& m, SkVector* t) const { return fSpotSet.find(s, m, t); }
    sk_sp<SkVertices> add(const SkPath& p, const SpotVerticesFactory& s, const SkMatrix& m, SkVector* t) { return fSpotSet.add(p, s, m, t); }

private:
    template <typename FACTORY, int MAX_ENTRIES>
    class Set {
    public:
        size_t size() const { return fSize; }
        sk_sp<SkVertices> find(const FACTORY& factory, const SkMatrix& matrix, SkVector* translate) const {
            for (int i = 0; i < MAX_ENTRIES; ++i) {
                if (!fEntries[i].fFactory.isCompatible(factory, translate)) continue;
                const SkMatrix& m = fEntries[i].fMatrix;
                if (matrix.hasPerspective() || m.hasPerspective()) {
                    if (matrix != m) continue;
                } else if (matrix.getScaleX() != m.getScaleX() || matrix.getSkewX() != m.getSkewX() ||
                           matrix.getScaleY() != m.getScaleY() || matrix.getSkewY() != m.getSkewY()) {
                    continue;
                }
                return fEntries[i].fVertices;
            }
            return nullptr;
        }
        sk_sp<SkVertices> add(const SkPath& path, const FACTORY& factory, const SkMatrix& matrix, SkVector* translate) {
            auto vertices = factory.makeVertices(path, matrix, translate);
            if (!vertices) return nullptr;
            int i = (fCount < MAX_ENTRIES) ? fCount++ : fRandom.nextULessThan(MAX_ENTRIES);
            if (fCount == MAX_ENTRIES && fEntries[i].fVertices) fSize -= fEntries[i].fVertices->approximateSize();
            fEntries[i] = {factory, vertices, matrix};
            fSize += vertices->approximateSize();
            return vertices;
        }
    private:
        struct Entry { FACTORY fFactory; sk_sp<SkVertices> fVertices; SkMatrix fMatrix; };
        std::array<Entry, MAX_ENTRIES> fEntries;
        int fCount = 0;
        size_t fSize = 0;
        SkRandom fRandom;
    };
    Set<AmbientVerticesFactory, 4> fAmbientSet;
    Set<SpotVerticesFactory, 4> fSpotSet;
};

class CachedTessellationsRec : public SkResourceCache::Rec {
public:
    CachedTessellationsRec(const SkResourceCache::Key& key, sk_sp<CachedTessellations> tess)
        : fTessellations(std::move(tess)) {
        fKey.reset(new uint8_t[key.size()]);
        memcpy(fKey.get(), &key, key.size());
    }
    const Key& getKey() const override { return *reinterpret_cast<SkResourceCache::Key*>(fKey.get()); }
    size_t bytesUsed() const override { return fTessellations->size(); }
    const char* getCategory() const override { return "tessellated shadow masks"; }
    sk_sp<CachedTessellations> refTessellations() const { return fTessellations; }
    template <typename F>
    sk_sp<SkVertices> find(const F& factory, const SkMatrix& m, SkVector* t) const {
        return fTessellations->find(factory, m, t);
    }
private:
    std::unique_ptr<uint8_t[]> fKey;
    sk_sp<CachedTessellations> fTessellations;
};

template <typename FACTORY>
struct FindContext {
    SK_ONLY_STACK_ALLOCATABLE;
    FindContext(const SkMatrix* vm, const FACTORY* f) : fViewMatrix(vm), fFactory(f) {}
    const SkMatrix* const fViewMatrix;
    sk_sp<SkVertices> fVertices;
    SkVector fTranslate = {0, 0};
    sk_sp<CachedTessellations> fTessellationsOnFailure;
    const FACTORY* fFactory;
};

template <typename FACTORY>
bool FindVisitor(const SkResourceCache::Rec& baseRec, void* ctx) {
    auto* fc = static_cast<FindContext<FACTORY>*>(ctx);
    const auto& rec = static_cast<const CachedTessellationsRec&>(baseRec);
    fc->fVertices = rec.find(*fc->fFactory, *fc->fViewMatrix, &fc->fTranslate);
    if (fc->fVertices) return true;
    fc->fTessellationsOnFailure = rec.refTessellations();
    return false;
}

class ShadowedPath {
public:
    SK_ONLY_STACK_ALLOCATABLE;
    ShadowedPath(const SkPath* path, const SkMatrix* viewMatrix)
        : fPath(path), fViewMatrix(viewMatrix)
#if defined(SK_GANESH)
        , fShapeForKey(*path, GrStyle::SimpleFill())
#endif
    {}
    const SkPath& path() const { return *fPath; }
    const SkMatrix& viewMatrix() const { return *fViewMatrix; }
#if defined(SK_GANESH)
    int keyBytes() const { return fShapeForKey.hasUnstyledKey() ? fShapeForKey.unstyledKeySize() * sizeof(uint32_t) : -1; }
    void writeKey(void* key) const { fShapeForKey.writeUnstyledKey(reinterpret_cast<uint32_t*>(key)); }
#else
    int keyBytes() const { return -1; }
    void writeKey(void*) const { SK_ABORT("Should never be called"); }
#endif
private:
    const SkPath* fPath;
    const SkMatrix* fViewMatrix;
#if defined(SK_GANESH)
    GrStyledShape fShapeForKey;
#endif
};

static void* kNamespace;

class ShadowInvalidator : public SkIDChangeListener {
public:
    explicit ShadowInvalidator(const SkResourceCache::Key& key) {
        fKey.reset(new uint8_t[key.size()]);
        memcpy(fKey.get(), &key, key.size());
    }
private:
    static bool FindVisitor(const SkResourceCache::Rec&, void*) { return false; }
    void changed() override {
        SkResourceCache::Find(*reinterpret_cast<SkResourceCache::Key*>(fKey.get()), FindVisitor, nullptr);
    }
    std::unique_ptr<uint8_t[]> fKey;
};

template <typename FACTORY, typename DrawProc>
bool draw_shadow(const FACTORY& factory, DrawProc&& drawProc, ShadowedPath& path, SkColor color) {
    FindContext<FACTORY> ctx(&path.viewMatrix(), &factory);
    SkResourceCache::Key* key = nullptr;
    AutoSTArray<128 / sizeof(SkResourceCache::Key), SkResourceCache::Key> keyStorage;
    int keyDataBytes = path.keyBytes();
    if (keyDataBytes >= 0) {
        keyStorage.reset(keyDataBytes + sizeof(SkResourceCache::Key));
        key = new (keyStorage.begin()) SkResourceCache::Key();
        path.writeKey(reinterpret_cast<uint8_t*>(keyStorage.begin()) + sizeof(SkResourceCache::Key));
        key->init(&kNamespace, kShadowCacheSharedID, keyDataBytes);
        SkResourceCache::Find(*key, FindVisitor<FACTORY>, &ctx);
    }
    sk_sp<SkVertices> vertices = std::move(ctx.fVertices);
    if (!vertices) {
        if (key) {
            auto tess = ctx.fTessellationsOnFailure ? std::move(ctx.fTessellationsOnFailure)
                                                    : sk_make_sp<CachedTessellations>();
            vertices = tess->add(path.path(), factory, path.viewMatrix(), &ctx.fTranslate);
            if (!vertices) return false;
            SkPathPriv::AddGenIDChangeListener(path.path(), sk_make_sp<ShadowInvalidator>(*key));
            SkResourceCache::Add(new CachedTessellationsRec(*key, std::move(tess)));
        } else {
            vertices = factory.makeVertices(path.path(), path.viewMatrix(), &ctx.fTranslate);
            if (!vertices) return false;
        }
    }
    drawProc(vertices.get(), SkBlendMode::kDst, make_shadow_paint(color),
             ctx.fTranslate.fX, ctx.fTranslate.fY, path.viewMatrix().hasPerspective());
    return true;
}
}  // namespace
#endif  // !defined(SK_ENABLE_OPTIMIZE_SIZE)

void SkShadowUtils::ComputeTonalColors(SkColor inAmbient, SkColor inSpot,
                                       SkColor* outAmbient, SkColor* outSpot) {
    skia_rs_shadow_compute_tonal_colors(inAmbient, inSpot, outAmbient, outSpot);
}

void SkShadowUtils::DrawShadow(SkCanvas* canvas, const SkPath& path, const SkPoint3& zPlaneParams,
                               const SkPoint3& lightPos, SkScalar lightRadius,
                               SkColor ambientColor, SkColor spotColor, uint32_t flags) {
    SkDrawShadowRec rec;
    const SkMatrix ctm = canvas->getTotalMatrix();
    if (skia_rs_shadow_fill_rec(to_p3(zPlaneParams), to_p3(lightPos), lightRadius, ambientColor,
                                spotColor, flags, as_mat(&ctm), as_rec(&rec))) {
        canvas->private_draw_shadow_rec(path, rec);
    }
}

bool SkShadowUtils::GetLocalBounds(const SkMatrix& ctm, const SkPath& path,
                                   const SkPoint3& zPlaneParams, const SkPoint3& lightPos,
                                   SkScalar lightRadius, uint32_t flags, SkRect* bounds) {
    SkDrawShadowRec rec;
    if (!skia_rs_shadow_fill_rec(to_p3(zPlaneParams), to_p3(lightPos), lightRadius, SK_ColorBLACK,
                                 SK_ColorBLACK, flags, as_mat(&ctm), as_rec(&rec))) {
        return false;
    }
    SkDrawShadowMetrics::GetLocalBounds(path, rec, ctm, bounds);
    return true;
}

void SkDevice::drawShadow(SkCanvas* canvas, const SkPath& path, const SkDrawShadowRec& rec) {
    if (!skia_rs_shadow_validate_rec(as_rec(&rec))) return;
    SkMatrix viewMatrix = this->localToDevice();
#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
    auto drawVertsProc = [this](const SkVertices* vertices, SkBlendMode mode, const SkPaint& paint,
                                SkScalar tx, SkScalar ty, bool hasPerspective) {
        if (vertices->priv().vertexCount()) {
            SkAutoDeviceTransformRestore adr(
                    this, hasPerspective ? SkM44() : this->localToDevice44() * SkM44::Translate(tx, ty));
            this->drawVertices(vertices, SkBlender::Mode(mode), paint, /*skipColorXform=*/true);
        }
    };
    ShadowedPath shadowedPath(&path, &viewMatrix);
    bool transparent = SkToBool(rec.fFlags & SkShadowFlags::kTransparentOccluder_ShadowFlag);
    bool useBlur = SkToBool(rec.fFlags & SkShadowFlags::kConcaveBlurOnly_ShadowFlag) && !path.isConvex();
    bool uncached = skia_rs_shadow_is_z_plane_tilted(to_p3(rec.fZPlaneParams)) || path.isVolatile();
#endif
    bool directional = SkToBool(rec.fFlags & SkShadowFlags::kDirectionalLight_ShadowFlag);
    SkPoint3 zPlaneParams = rec.fZPlaneParams, devLightPos = rec.fLightPos;
    if (!directional) viewMatrix.mapPoints({(SkPoint*)&devLightPos.fX, 1});
    float lightRadius = rec.fLightRadius;

    if (SkColorGetA(rec.fAmbientColor) > 0) {
        SkAutoDeviceTransformRestore adr(this, SkM44());
        bool success = false;
#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
        if (uncached && !useBlur) {
            if (auto v = SkShadowTessellator::MakeAmbient(path, viewMatrix, zPlaneParams, transparent)) {
                this->drawVertices(v.get(), SkBlender::Mode(SkBlendMode::kDst),
                                   make_shadow_paint(rec.fAmbientColor), true);
                success = true;
            }
        }
        if (!success && !useBlur) {
            AmbientVerticesFactory factory{
                    zPlaneParams.fZ, transparent,
                    viewMatrix.hasPerspective() ? SkVector{0, 0}
                                                : SkVector{viewMatrix.getTranslateX(), viewMatrix.getTranslateY()}};
            success = draw_shadow(factory, drawVertsProc, shadowedPath, rec.fAmbientColor);
        }
#endif
        if (!success) {
            SkPath devSpacePath = path.makeTransform(canvas->getLocalToDeviceAs3x3());
            devSpacePath.setIsVolatile(true);
            SkScalar blurRadius = 0.0f, strokeWidth = 0.0f;
            skia_rs_shadow_ambient_blur_fallback_params(zPlaneParams.fZ, &blurRadius, &strokeWidth);
            SkAutoCanvasRestore autoRestore(canvas, true);
            canvas->setMatrix(SkM44());
            SkPaint paint;
            paint.setColor(rec.fAmbientColor);
            paint.setStrokeWidth(strokeWidth);
            paint.setStyle(SkPaint::kStrokeAndFill_Style);
            paint.setMaskFilter(SkMaskFilter::MakeBlur(
                    kNormal_SkBlurStyle, SkBlurMask::ConvertRadiusToSigma(blurRadius), false));
            canvas->drawPath(devSpacePath, paint);
        }
    }

    if (SkColorGetA(rec.fSpotColor) > 0) {
        SkAutoDeviceTransformRestore adr(this, SkM44());
        bool success = false;
#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
        if (uncached && !useBlur) {
            if (auto v = SkShadowTessellator::MakeSpot(path, viewMatrix, zPlaneParams, devLightPos,
                                                       lightRadius, transparent, directional)) {
                this->drawVertices(v.get(), SkBlender::Mode(SkBlendMode::kDst),
                                   make_shadow_paint(rec.fSpotColor), true);
                success = true;
            }
        }
        if (!success && !useBlur) {
            FfiSpotFactoryParams sp = skia_rs_shadow_compute_spot_factory_params(
                    to_rect(path.getBounds()), path.isConvex(), as_mat(&viewMatrix),
                    zPlaneParams.fZ, to_p3(devLightPos), lightRadius, transparent, directional);
            SpotVerticesFactory factory{from_pt(sp.offset), from_pt(sp.local_center), zPlaneParams.fZ,
                                        devLightPos, lightRadius,
                                        static_cast<SpotVerticesFactory::OccluderType>(sp.occluder_type)};
            success = draw_shadow(factory, drawVertsProc, shadowedPath, rec.fSpotColor);
        }
#endif
        if (!success) {
            SkMatrix shadowMatrix;
            SkScalar radius;
            if (!SkDrawShadowMetrics::GetSpotShadowTransform(
                        devLightPos, lightRadius, canvas->getLocalToDeviceAs3x3(), zPlaneParams,
                        path.getBounds(), directional, &shadowMatrix, &radius)) {
                return;
            }
            SkAutoCanvasRestore autoRestore(canvas, true);
            canvas->setMatrix(shadowMatrix);
            SkPaint paint;
            paint.setColor(rec.fSpotColor);
            paint.setMaskFilter(SkMaskFilter::MakeBlur(
                    kNormal_SkBlurStyle, SkBlurMask::ConvertRadiusToSigma(radius), false));
            canvas->drawPath(path, paint);
        }
    }
}
