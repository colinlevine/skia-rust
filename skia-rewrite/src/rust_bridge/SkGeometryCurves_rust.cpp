/*
 * Safe Rust bridge for Layer 1.2 skia-rs-geometry (Batch 3):
 *   SkGeometry, SkLineClipper, SkQuadClipper, SkCubicClipper, SkEdgeClipper.
 */

#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "src/core/SkCubicClipper.h"
#include "src/core/SkEdgeClipper.h"
#include "src/core/SkGeometry.h"
#include "src/core/SkLineClipper.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkQuadClipper.h"
#include "src/rust_bridge/gen/skia_rs_geometry_curves.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>

static_assert(sizeof(SkConic) == 28);
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkMatrix) == 40);

namespace {
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_d7fee8
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_d7fee8
inline SkiaRsPoint rs(SkPoint p) { return std::bit_cast<SkiaRsPoint>(p); }
#endif
inline SkPoint sk(SkiaRsPoint p) { return std::bit_cast<SkPoint>(p); }
inline SkRect sk(Rect r) { return std::bit_cast<SkRect>(r); }
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
inline SkiaRsPoint* rs(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
inline const SkiaRsPoint* rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
inline Conic* rs(SkConic* c) { return reinterpret_cast<Conic*>(c); }
inline const Conic* rs(const SkConic* c) { return reinterpret_cast<const Conic*>(c); }
#ifndef SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
#define SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
inline const Rect* rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
#define SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
inline const Matrix* rs(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
}  // namespace

// --- SkGeometry ---

int SkFindUnitQuadRoots(SkScalar A, SkScalar B, SkScalar C, SkScalar roots[2]) {
    return skia_rs_find_unit_quad_roots(A, B, C, roots);
}

void SkEvalQuadAt(const SkPoint src[3], SkScalar t, SkPoint* pt, SkVector* tangent) {
    if (pt) { *pt = sk(skia_rs_eval_quad_at(rs(src), t)); }
    if (tangent) { *tangent = sk(skia_rs_eval_quad_tangent_at(rs(src), t)); }
}

SkPoint SkEvalQuadAt(const SkPoint src[3], SkScalar t) { return sk(skia_rs_eval_quad_at(rs(src), t)); }
SkVector SkEvalQuadTangentAt(const SkPoint src[3], SkScalar t) { return sk(skia_rs_eval_quad_tangent_at(rs(src), t)); }
void SkChopQuadAt(const SkPoint src[3], SkPoint dst[5], SkScalar t) { skia_rs_chop_quad_at(rs(src), rs(dst), t); }
void SkChopQuadAtHalf(const SkPoint src[3], SkPoint dst[5]) { skia_rs_chop_quad_at(rs(src), rs(dst), 0.5f); }
float SkMeasureAngleBetweenVectors(SkVector a, SkVector b) { return skia_rs_measure_angle_between_vectors(rs(a), rs(b)); }
SkVector SkFindBisector(SkVector a, SkVector b) { return sk(skia_rs_find_bisector(rs(a), rs(b))); }
float SkFindQuadMidTangent(const SkPoint src[3]) { return skia_rs_find_quad_mid_tangent(rs(src)); }
int SkFindQuadExtrema(SkScalar a, SkScalar b, SkScalar c, SkScalar tValue[1]) { return skia_rs_find_quad_extrema(a, b, c, tValue); }
int SkChopQuadAtYExtrema(const SkPoint src[3], SkPoint dst[5]) { return skia_rs_chop_quad_at_y_extrema(rs(src), rs(dst)); }
int SkChopQuadAtXExtrema(const SkPoint src[3], SkPoint dst[5]) { return skia_rs_chop_quad_at_x_extrema(rs(src), rs(dst)); }
SkScalar SkFindQuadMaxCurvature(const SkPoint src[3]) { return skia_rs_find_quad_max_curvature(rs(src)); }
int SkChopQuadAtMaxCurvature(const SkPoint src[3], SkPoint dst[5]) { return skia_rs_chop_quad_at_max_curvature(rs(src), rs(dst)); }
void SkConvertQuadToCubic(const SkPoint src[3], SkPoint dst[4]) { skia_rs_convert_quad_to_cubic(rs(src), rs(dst)); }

void SkEvalCubicAt(const SkPoint src[4], SkScalar t, SkPoint* loc, SkVector* tangent, SkVector* curvature) {
    skia_rs_eval_cubic_at(rs(src), t, rs(loc), rs(tangent), rs(curvature));
}
int SkFindCubicExtrema(SkScalar a, SkScalar b, SkScalar c, SkScalar d, SkScalar tValues[2]) { return skia_rs_find_cubic_extrema(a, b, c, d, tValues); }
void SkChopCubicAt(const SkPoint src[4], SkPoint dst[7], SkScalar t) { skia_rs_chop_cubic_at_1(rs(src), rs(dst), t); }
void SkChopCubicAt(const SkPoint src[4], SkPoint dst[10], float t0, float t1) { skia_rs_chop_cubic_at_2(rs(src), rs(dst), t0, t1); }
void SkChopCubicAt(const SkPoint src[4], SkPoint dst[], const SkScalar tValues[], int tCount) { skia_rs_chop_cubic_at_many(rs(src), rs(dst), tValues, tCount); }
void SkChopCubicAtHalf(const SkPoint src[4], SkPoint dst[7]) { skia_rs_chop_cubic_at_1(rs(src), rs(dst), 0.5f); }
float SkMeasureNonInflectCubicRotation(const SkPoint pts[4]) { return skia_rs_measure_non_inflect_cubic_rotation(rs(pts)); }
float SkFindCubicMidTangent(const SkPoint src[4]) { return skia_rs_find_cubic_mid_tangent(rs(src)); }
int SkChopCubicAtYExtrema(const SkPoint src[4], SkPoint dst[10]) { return skia_rs_chop_cubic_at_y_extrema(rs(src), rs(dst)); }
int SkChopCubicAtXExtrema(const SkPoint src[4], SkPoint dst[10]) { return skia_rs_chop_cubic_at_x_extrema(rs(src), rs(dst)); }
int SkFindCubicInflections(const SkPoint src[4], SkScalar tValues[2]) { return skia_rs_find_cubic_inflections(rs(src), tValues); }
int SkChopCubicAtInflections(const SkPoint src[4], SkPoint dst[10]) { return skia_rs_chop_cubic_at_inflections(rs(src), rs(dst)); }
SkCubicType SkClassifyCubic(const SkPoint P[4], double t[2], double s[2], double d[4]) { return static_cast<SkCubicType>(skia_rs_classify_cubic(rs(P), t, s, d)); }
int SkFindCubicMaxCurvature(const SkPoint src[4], SkScalar tValues[3]) { return skia_rs_find_cubic_max_curvature(rs(src), tValues); }
int SkChopCubicAtMaxCurvature(const SkPoint src[4], SkPoint dst[13], SkScalar tValues[3]) { return skia_rs_chop_cubic_at_max_curvature(rs(src), rs(dst), tValues); }
SkScalar SkFindCubicCusp(const SkPoint src[4]) { return skia_rs_find_cubic_cusp(rs(src)); }
bool SkChopMonoCubicAtY(const SkPoint src[4], SkScalar y, SkPoint dst[7]) { return skia_rs_chop_mono_cubic_at_y(rs(src), y, rs(dst)); }
bool SkChopMonoCubicAtX(const SkPoint src[4], SkScalar x, SkPoint dst[7]) { return skia_rs_chop_mono_cubic_at_x(rs(src), x, rs(dst)); }

bool SkConic::chopAt(SkScalar t, SkConic dst[2]) const { return skia_rs_conic_chop_at(rs(this), t, rs(dst)); }
void SkConic::chopAt(SkScalar t1, SkScalar t2, SkConic* dst) const { skia_rs_conic_chop_at_range(rs(this), t1, t2, rs(dst)); }
SkPoint SkConic::evalAt(SkScalar t) const { return sk(skia_rs_conic_eval_at(rs(this), t)); }
SkVector SkConic::evalTangentAt(SkScalar t) const { return sk(skia_rs_conic_eval_tangent_at(rs(this), t)); }
void SkConic::evalAt(SkScalar t, SkPoint* pt, SkVector* tangent) const {
    if (pt) { *pt = sk(skia_rs_conic_eval_at(rs(this), t)); }
    if (tangent) { *tangent = sk(skia_rs_conic_eval_tangent_at(rs(this), t)); }
}
void SkConic::chop(SkConic* SK_RESTRICT dst) const { skia_rs_conic_chop(rs(this), rs(dst)); }
void SkConic::computeAsQuadError(SkVector* err) const { *err = sk(skia_rs_conic_compute_as_quad_error(rs(this))); }
bool SkConic::asQuadTol(SkScalar tol) const { return skia_rs_conic_as_quad_tol(rs(this), tol); }
int SkConic::computeQuadPOW2(SkScalar tol) const { return skia_rs_conic_compute_quad_pow2(rs(this), tol); }
int SkConic::chopIntoQuadsPOW2(SkPoint pts[], int pow2) const { return skia_rs_conic_chop_into_quads_pow2(rs(this), rs(pts), pow2); }
float SkConic::findMidTangent() const { return skia_rs_conic_find_mid_tangent(rs(this)); }
bool SkConic::findXExtrema(SkScalar* t) const { return skia_rs_conic_find_x_extrema(rs(this), t); }
bool SkConic::findYExtrema(SkScalar* t) const { return skia_rs_conic_find_y_extrema(rs(this), t); }
bool SkConic::chopAtXExtrema(SkConic dst[2]) const { return skia_rs_conic_chop_at_x_extrema(rs(this), rs(dst)); }
bool SkConic::chopAtYExtrema(SkConic dst[2]) const { return skia_rs_conic_chop_at_y_extrema(rs(this), rs(dst)); }
void SkConic::computeTightBounds(SkRect* bounds) const { *bounds = sk(skia_rs_conic_compute_tight_bounds(rs(this))); }
void SkConic::computeFastBounds(SkRect* bounds) const { *bounds = sk(skia_rs_conic_compute_fast_bounds(rs(this))); }
SkScalar SkConic::TransformW(const SkPoint pts[3], SkScalar w, const SkMatrix& matrix) { return skia_rs_conic_transform_w(rs(pts), w, rs(&matrix)); }
int SkConic::BuildUnitArc(const SkVector& uStart, const SkVector& uStop, SkPathDirection dir,
                          const SkMatrix* userMatrix, SkConic dst[kMaxConicsForArc]) {
    return skia_rs_conic_build_unit_arc(rs(uStart), rs(uStop), dir == SkPathDirection::kCCW, rs(userMatrix), rs(dst));
}

// --- SkLineClipper / SkQuadClipper / SkCubicClipper ---

bool SkLineClipper::IntersectLine(const SkPoint src[2], const SkRect& clip, SkPoint dst[2]) {
    return skia_rs_line_clipper_intersect_line(rs(src), rs(&clip), rs(dst));
}
int SkLineClipper::ClipLine(const SkPoint pts[2], const SkRect& clip, SkPoint lines[kMaxPoints], bool canCullToTheRight) {
    return skia_rs_line_clipper_clip_line(rs(pts), rs(&clip), rs(lines), canCullToTheRight);
}

SkQuadClipper::SkQuadClipper() { fClip.setEmpty(); }
void SkQuadClipper::setClip(const SkIRect& clip) { fClip.set(clip); }
bool SkQuadClipper::clipQuad(SkSpan<const SkPoint, 3> srcPts, SkSpan<SkPoint, 3> dst) {
    return skia_rs_quad_clipper_clip_quad(rs(&fClip), rs(srcPts.data()), rs(dst.data()));
}

SkCubicClipper::SkCubicClipper() { fClip.setEmpty(); }
void SkCubicClipper::setClip(const SkIRect& clip) { fClip.set(clip); }
bool SkCubicClipper::ChopMonoAtY(SkSpan<const SkPoint, 4> pts, SkScalar y, SkScalar* t) {
    return skia_rs_cubic_clipper_chop_mono_at_y(rs(pts.data()), y, t);
}
bool SkCubicClipper::clipCubic(SkSpan<const SkPoint, 4> srcPts, SkSpan<SkPoint, 4> dst) {
    return skia_rs_cubic_clipper_clip_cubic(rs(&fClip), rs(srcPts.data()), rs(dst.data()));
}

// --- SkEdgeClipper ---

static_assert(sizeof(SkPathVerb) == 1);
static_assert(static_cast<uint8_t>(SkPathVerb::kLine) == 1);
static_assert(static_cast<uint8_t>(SkPathVerb::kQuad) == 2);
static_assert(static_cast<uint8_t>(SkPathVerb::kCubic) == 4);

static bool finish_edge_clip(bool ok, size_t verbCount, SkPathVerb* verbs, SkPoint* pts,
                             SkPathVerb** currVerb, SkPathVerb** stopVerb, SkPoint** currPt) {
    *stopVerb = verbs + verbCount;
    *currPt = pts;
    *currVerb = verbs;
    return ok;
}

bool SkEdgeClipper::clipLine(SkPoint p0, SkPoint p1, const SkRect& clip) {
    size_t n = 0;
    bool ok = skia_rs_edge_clipper_clip_line(rs(p0), rs(p1), rs(&clip), fCanCullToTheRight,
            reinterpret_cast<uint8_t*>(fVerbs), &n, rs(fPoints));
    return finish_edge_clip(ok, n, fVerbs, fPoints, &fCurrVerb, &fCurrVerbStop, &fCurrPoint);
}

bool SkEdgeClipper::clipQuad(const SkPoint srcPts[3], const SkRect& clip) {
    size_t n = 0;
    bool ok = skia_rs_edge_clipper_clip_quad(rs(srcPts), rs(&clip), fCanCullToTheRight,
            reinterpret_cast<uint8_t*>(fVerbs), &n, rs(fPoints));
    return finish_edge_clip(ok, n, fVerbs, fPoints, &fCurrVerb, &fCurrVerbStop, &fCurrPoint);
}

bool SkEdgeClipper::clipCubic(const SkPoint srcPts[4], const SkRect& clip) {
    size_t n = 0;
    bool ok = skia_rs_edge_clipper_clip_cubic(rs(srcPts), rs(&clip), fCanCullToTheRight,
            reinterpret_cast<uint8_t*>(fVerbs), &n, rs(fPoints));
    return finish_edge_clip(ok, n, fVerbs, fPoints, &fCurrVerb, &fCurrVerbStop, &fCurrPoint);
}

std::optional<SkPathVerb> SkEdgeClipper::next(SkPoint pts[]) {
    if (fCurrVerb >= fCurrVerbStop) {
        return {};
    }
    auto verb = *fCurrVerb++;
    size_t count = verb == SkPathVerb::kLine ? 2 : verb == SkPathVerb::kQuad ? 3 : verb == SkPathVerb::kCubic ? 4 : 0;
    if (count) {
        memcpy(pts, fCurrPoint, count * sizeof(SkPoint));
        fCurrPoint += count;
    }
    return verb;
}

void SkEdgeClipper::ClipPath(const SkPathRaw& raw, const SkRect& clip, bool canCullToTheRight,
                             void (*consume)(SkEdgeClipper*, bool newCtr, void* ctx), void* ctx) {
    SkAutoConicToQuads quadder;
    SkPathEdgeIter iter(raw);
    SkEdgeClipper clipper(canCullToTheRight);

    while (auto e = iter.next()) {
        switch (e.fEdge) {
            case SkPathEdgeIter::Edge::kLine:
                if (clipper.clipLine(e.fPts[0], e.fPts[1], clip)) { consume(&clipper, e.fIsNewContour, ctx); }
                break;
            case SkPathEdgeIter::Edge::kQuad:
                if (clipper.clipQuad(e.fPts, clip)) { consume(&clipper, e.fIsNewContour, ctx); }
                break;
            case SkPathEdgeIter::Edge::kConic: {
                const SkPoint* q = quadder.computeQuads(e.fPts, iter.conicWeight(), 0.25f);
                for (int i = 0; i < quadder.countQuads(); ++i, q += 2) {
                    if (clipper.clipQuad(q, clip)) { consume(&clipper, e.fIsNewContour, ctx); }
                }
            } break;
            case SkPathEdgeIter::Edge::kCubic:
                if (clipper.clipCubic(e.fPts, clip)) { consume(&clipper, e.fIsNewContour, ctx); }
                break;
            default:
                break;
        }
    }
}
