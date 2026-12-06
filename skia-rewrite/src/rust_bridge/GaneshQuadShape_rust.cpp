/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/geometry/GrPathUtils.cpp
 *   - src/gpu/ganesh/geometry/GrQuad.cpp
 *   - src/gpu/ganesh/geometry/GrQuadUtils.cpp
 *   - src/gpu/ganesh/geometry/GrShape.cpp
 *   - src/gpu/ganesh/geometry/GrStyledShape.cpp
 *
 * Delegates all geometry, quad clipping/tessellation, curve subdivision, KLM
 * implicitization, shape simplification, and style key generation to safe Rust
 * (`skia-rs-ganesh-geom`).
 */
#include "src/gpu/ganesh/geometry/GrPathUtils.h"
#include "src/gpu/ganesh/geometry/GrQuad.h"
#include "src/gpu/ganesh/geometry/GrQuadUtils.h"
#include "src/gpu/ganesh/geometry/GrShape.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "include/core/SkArc.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkStrokeRec.h"
#include "include/private/SkAlign.h"
#include "include/private/SkDebug.h"
#include "include/private/SkIDChangeListener.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkPathPriv.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_geom.h"
#include <cmath>
#include <cstdint>
#include <cstring>
#include <optional>
#include <utility>
using namespace skia_private;

namespace {
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint) && sizeof(SkRect) == sizeof(Rect) &&
              sizeof(GrQuad) == 52 && sizeof(DrawQuad) == 108 && sizeof(GrQuadUtils::TessellationHelper) == 336);
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_pt_SkPoint_fd0782
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_pt_SkPoint_fd0782
inline SkiaRsPoint rs_pt(SkPoint p) { return {p.fX, p.fY}; }
#endif
inline SkPoint sk_pt(SkiaRsPoint p) { return {p.x, p.y}; }
#ifndef SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_2e79d8
#define SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_2e79d8
inline Rect rs_rect(SkRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
inline SkRect sk_rect(Rect r) { return {r.left, r.top, r.right, r.bottom}; }
inline const Rect* rs_rect_ptr(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
inline Rect* rs_rect_ptr(SkRect* r) { return reinterpret_cast<Rect*>(r); }
inline const SkiaRsPoint* rs_pts(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
inline SkiaRsPoint* rs_pts(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
inline const FfiQuad* rs_quad(const GrQuad* q) { return reinterpret_cast<const FfiQuad*>(q); }
inline FfiQuad* rs_quad(GrQuad* q) { return reinterpret_cast<FfiQuad*>(q); }
inline FfiDrawQuad* rs_dquad(DrawQuad* dq) { return reinterpret_cast<FfiDrawQuad*>(dq); }
inline FfiRRect to_ffi_rrect(const SkRRect& rr) {
    FfiRRect out{};
    out.rect = rs_rect(rr.rect());
    for (int i = 0; i < 4; ++i) { out.radii[i] = rs_pt(rr.radii(static_cast<SkRRect::Corner>(i))); }
    out.rtype = static_cast<int32_t>(rr.getType());
    return out;
}

inline SkRRect from_ffi_rrect(const FfiRRect& rr) {
    SkRRect out;
    out.setRectRadii(sk_rect(rr.rect), reinterpret_cast<const SkVector*>(rr.radii));
    return out;
}

inline FfiShapeData shape_to_ffi(const GrShape& s) {
    FfiShapeData d{};
    d.shape_type = static_cast<uint8_t>(s.type());
    d.start = static_cast<uint8_t>(s.startIndex());
    d.cw = (s.dir() == SkPathDirection::kCW);
    d.inverted = s.inverted();
    switch (s.type()) {
        case GrShape::Type::kPoint: d.point = rs_pt(s.point()); break;
        case GrShape::Type::kRect:  d.rect = rs_rect(s.rect()); break;
        case GrShape::Type::kRRect: d.rrect = to_ffi_rrect(s.rrect()); break;
        case GrShape::Type::kArc: d.arc = {rs_rect(s.arc().fOval), s.arc().fStartAngle, s.arc().fSweepAngle,
                     s.arc().isWedge()};
            break;
        case GrShape::Type::kLine: d.line = {rs_pt(s.line().fP1), rs_pt(s.line().fP2)};
            break;
        case GrShape::Type::kEmpty:
        case GrShape::Type::kPath: break;
    }
    return d;
}

inline void apply_ffi_to_shape(const FfiShapeData& d, GrShape* s) {
    SkPathDirection dir = d.cw ? SkPathDirection::kCW : SkPathDirection::kCCW;
    switch (static_cast<GrShape::Type>(d.shape_type)) {
        case GrShape::Type::kEmpty: s->reset(); break;
        case GrShape::Type::kPoint: s->setPoint(sk_pt(d.point)); break;
        case GrShape::Type::kLine:  s->setLine({sk_pt(d.line.p1), sk_pt(d.line.p2)}); break;
        case GrShape::Type::kRect: s->setRect(sk_rect(d.rect));
            s->setPathWindingParams(dir, d.start);
            break;
        case GrShape::Type::kRRect: s->setRRect(from_ffi_rrect(d.rrect));
            s->setPathWindingParams(dir, d.start);
            break;
        case GrShape::Type::kArc: s->setArc(SkArc::Make(sk_rect(d.arc.oval), d.arc.start_angle, d.arc.sweep_angle,
                                  d.arc.is_wedge ? SkArc::Type::kWedge : SkArc::Type::kArc));
            break;
        case GrShape::Type::kPath: break;
    }
    s->setInverted(d.inverted);
}
} // namespace

// 1. GrPathUtils
SkScalar GrPathUtils::scaleToleranceToSrc(SkScalar devTol, const SkMatrix& viewM, const SkRect& pathBounds) {
    float m9[9];
    viewM.get9(m9);
    return skia_rs_ganesh_scale_tolerance_to_src(devTol, m9, rs_rect_ptr(&pathBounds));
}

uint32_t GrPathUtils::quadraticPointCount(const SkPoint points[], SkScalar tol) {
    return skia_rs_ganesh_quadratic_point_count(rs_pts(points), tol);
}

uint32_t GrPathUtils::generateQuadraticPoints(const SkPoint& p0, const SkPoint& p1, const SkPoint& p2, SkScalar tolSqd,
                                              SkPoint** points, uint32_t pointsLeft) {
    uint32_t written = skia_rs_ganesh_generate_quadratic_points(
            rs_pt(p0), rs_pt(p1), rs_pt(p2), tolSqd, rs_pts(*points), pointsLeft);
    *points += written;
    return written;
}

uint32_t GrPathUtils::cubicPointCount(const SkPoint points[], SkScalar tol) {
    return skia_rs_ganesh_cubic_point_count(rs_pts(points), tol);
}

uint32_t GrPathUtils::generateCubicPoints(const SkPoint& p0, const SkPoint& p1, const SkPoint& p2, const SkPoint& p3,
                                          SkScalar tolSqd, SkPoint** points, uint32_t pointsLeft) {
    uint32_t written = skia_rs_ganesh_generate_cubic_points(
            rs_pt(p0), rs_pt(p1), rs_pt(p2), rs_pt(p3), tolSqd, rs_pts(*points), pointsLeft);
    *points += written;
    return written;
}

void GrPathUtils::QuadUVMatrix::set(const SkPoint qPts[3]) { skia_rs_ganesh_quad_uv_matrix_set(rs_pts(qPts), fM); }
void GrPathUtils::getConicKLM(const SkPoint p[3], const SkScalar weight, SkMatrix* out) {
    float klm[9];
    skia_rs_ganesh_get_conic_klm(rs_pts(p), weight, klm);
    out->set9(klm);
}

void GrPathUtils::convertCubicToQuads(const SkPoint p[4], SkScalar tolScale, TArray<SkPoint, true>* quads) {
    FfiPointVec* vec = skia_rs_ganesh_convert_cubic_to_quads(rs_pts(p), tolScale);
    size_t len = 0;
    const SkiaRsPoint* data = skia_rs_ganesh_point_vec_data(vec, &len);
    if (data && len > 0) { quads->push_back_n(static_cast<int>(len), reinterpret_cast<const SkPoint*>(data)); }
    skia_rs_ganesh_point_vec_free(vec);
}

void GrPathUtils::convertCubicToQuadsConstrainToTangents(const SkPoint p[4], SkScalar tolScale,
                                                         SkPathFirstDirection dir, TArray<SkPoint, true>* quads) {
    int32_t d = dir == SkPathFirstDirection::kCW ? 0 : (dir == SkPathFirstDirection::kCCW ? 1 : 2);
    FfiPointVec* vec = skia_rs_ganesh_convert_cubic_to_quads_constrain_to_tangents(rs_pts(p), tolScale, d);
    size_t len = 0;
    const SkiaRsPoint* data = skia_rs_ganesh_point_vec_data(vec, &len);
    if (data && len > 0) { quads->push_back_n(static_cast<int>(len), reinterpret_cast<const SkPoint*>(data)); }
    skia_rs_ganesh_point_vec_free(vec);
}

// 2. GrQuad & GrQuadUtils (zero-copy direct pass on GrQuad / DrawQuad / TessellationHelper)
GrQuad GrQuad::MakeFromRect(const SkRect& rect, const SkMatrix& m) {
    float m9[9];
    m.get9(m9);
    GrQuad q;
    skia_rs_ganesh_quad_make_from_rect(rs_rect_ptr(&rect), m9, rs_quad(&q));
    return q;
}

GrQuad GrQuad::MakeFromSkQuad(const SkPoint pts[4], const SkMatrix& matrix) {
    float m9[9];
    matrix.get9(m9);
    GrQuad q;
    skia_rs_ganesh_quad_make_from_sk_quad(rs_pts(pts), m9, rs_quad(&q));
    return q;
}

bool GrQuad::aaHasEffectOnRect(GrQuadAAFlags edgeFlags) const {
    return skia_rs_ganesh_quad_aa_has_effect_on_rect(rs_quad(this), static_cast<uint32_t>(edgeFlags));
}

bool GrQuad::asRect(SkRect* rect) const { return skia_rs_ganesh_quad_as_rect(rs_quad(this), rs_rect_ptr(rect)); }
SkRect GrQuad::projectedBounds() const { return sk_rect(skia_rs_ganesh_quad_projected_bounds(rs_quad(this))); }
namespace GrQuadUtils {
void ResolveAAType(GrAAType requestedAAType, GrQuadAAFlags requestedEdgeFlags,
                   const GrQuad& quad, GrAAType* outAAtype, GrQuadAAFlags* outEdgeFlags) {
    uint32_t outAA = 0, outFlags = 0;
    skia_rs_ganesh_quad_resolve_aa_type(static_cast<uint32_t>(requestedAAType),
                                        static_cast<uint32_t>(requestedEdgeFlags), rs_quad(&quad), &outAA, &outFlags);
    *outAAtype = static_cast<GrAAType>(outAA);
    *outEdgeFlags = static_cast<GrQuadAAFlags>(outFlags);
}

int ClipToW0(DrawQuad* quad, DrawQuad* extraVertices) {
    return skia_rs_ganesh_quad_clip_to_w0(rs_dquad(quad), rs_dquad(extraVertices));
}

bool CropToRect(const SkRect& cropRect, GrAA cropAA, DrawQuad* quad, bool computeLocal) {
    return skia_rs_ganesh_quad_crop_to_rect(rs_rect_ptr(&cropRect), cropAA == GrAA::kYes, rs_dquad(quad), computeLocal);
}

bool WillUseHairline(const GrQuad& quad, GrAAType aaType, GrQuadAAFlags edgeFlags) {
    return skia_rs_ganesh_quad_will_use_hairline(
            rs_quad(&quad), static_cast<uint32_t>(aaType), static_cast<uint32_t>(edgeFlags));
}

void TessellationHelper::reset(const GrQuad& deviceQuad, const GrQuad* localQuad) {
    skia_rs_ganesh_tess_helper_reset(
            reinterpret_cast<FfiTessellationHelper*>(this), rs_quad(&deviceQuad), rs_quad(localQuad));
}

skvx::float4 TessellationHelper::inset(const skvx::float4& edgeDistances, GrQuad* deviceInset, GrQuad* localInset) {
    float dists[4], cov[4] = {1.f, 1.f, 1.f, 1.f};
    edgeDistances.store(dists);
    skia_rs_ganesh_tess_helper_inset(reinterpret_cast<FfiTessellationHelper*>(this), dists,
            rs_quad(deviceInset), rs_quad(localInset), cov);
    return skvx::float4::Load(cov);
}

void TessellationHelper::outset(const skvx::float4& edgeDistances, GrQuad* deviceOutset, GrQuad* localOutset) {
    float dists[4];
    edgeDistances.store(dists);
    skia_rs_ganesh_tess_helper_outset(reinterpret_cast<FfiTessellationHelper*>(this), dists,
            rs_quad(deviceOutset), rs_quad(localOutset));
}

void TessellationHelper::getEdgeEquations(skvx::float4* a, skvx::float4* b, skvx::float4* c) {
    float ea[4], eb[4], ec[4];
    skia_rs_ganesh_tess_helper_get_edge_equations(reinterpret_cast<FfiTessellationHelper*>(this), ea, eb, ec);
    *a = skvx::float4::Load(ea);
    *b = skvx::float4::Load(eb);
    *c = skvx::float4::Load(ec);
}

skvx::float4 TessellationHelper::getEdgeLengths() {
    float lens[4];
    skia_rs_ganesh_tess_helper_get_edge_lengths(reinterpret_cast<const FfiTessellationHelper*>(this), lens);
    return skvx::float4::Load(lens);
}

bool TessellationHelper::isSubpixel() {
    return skia_rs_ganesh_tess_helper_is_subpixel(reinterpret_cast<FfiTessellationHelper*>(this));
}
} // namespace GrQuadUtils

// 3. GrShape
GrShape& GrShape::operator=(const GrShape& shape) {
    switch (shape.type()) {
        case Type::kEmpty: this->reset();
            break;
        case Type::kPoint: this->setPoint(shape.fPoint);
            break;
        case Type::kRect: this->setRect(shape.fRect);
            break;
        case Type::kRRect: this->setRRect(shape.fRRect);
            break;
        case Type::kPath: this->setPath(shape.fPath);
            break;
        case Type::kArc: this->setArc(shape.fArc);
            break;
        case Type::kLine: this->setLine(shape.fLine);
            break;
    }
    fStart = shape.fStart;
    fCW = shape.fCW;
    fInverted = shape.fInverted;
    return *this;
}

uint32_t GrShape::stateKey() const {
    uint32_t fillType = this->isPath() ? static_cast<uint32_t>(fPath.getFillType()) : 0;
    return skia_rs_ganesh_shape_state_key(static_cast<uint8_t>(fType), fillType, fInverted, fStart, fCW);
}

bool GrShape::simplifyPath(unsigned flags) {
    SkASSERT(this->isPath());
    SkPoint pts[2];
    if (fPath.isEmpty()) {
        this->setType(Type::kEmpty);
        return false;
    }
    if (fPath.isLine(pts)) {
        this->simplifyLine(pts[0], pts[1], flags);
        return false;
    }
    if (auto info = SkPathPriv::IsRRect(fPath)) {
        this->simplifyRRect(info->fRRect, info->fDirection, info->fStartIndex, flags);
        return true;
    }
    if (auto info = SkPathPriv::IsOval(fPath)) {
        this->simplifyRRect(SkRRect::MakeOval(info->fBounds), info->fDirection, info->fStartIndex * 2, flags);
        return true;
    }
    if (auto info = SkPathPriv::IsSimpleRect(fPath, (flags & kSimpleFill_Flag))) {
        this->simplifyRect(info->fRect, info->fDirection, info->fStartIndex, flags);
        return true;
    }
    if (flags & kIgnoreWinding_Flag) {
        SkRect rect;
        bool closed;
        if (fPath.isRect(&rect, &closed) && (closed || (flags & kSimpleFill_Flag))) {
            this->simplifyRect(rect, kDefaultDir, kDefaultStart, flags);
            return true;
        }
    }
    return false;
}

bool GrShape::simplifyArc(unsigned flags) {
    SkASSERT(this->isArc());
    FfiShapeData d = shape_to_ffi(*this);
    bool wasClosed = skia_rs_ganesh_shape_simplify_non_path(&d, flags);
    apply_ffi_to_shape(d, this);
    return wasClosed;
}

void GrShape::simplifyRRect(const SkRRect& rrect, SkPathDirection dir, unsigned start, unsigned flags) {
    FfiShapeData d = shape_to_ffi(*this);
    skia_rs_ganesh_shape_simplify_rrect(&d, to_ffi_rrect(rrect), dir == SkPathDirection::kCW,
                                        static_cast<uint8_t>(start), flags);
    apply_ffi_to_shape(d, this);
}

void GrShape::simplifyRect(const SkRect& rect, SkPathDirection dir, unsigned start, unsigned flags) {
    FfiShapeData d = shape_to_ffi(*this);
    skia_rs_ganesh_shape_simplify_rect(&d, rs_rect(rect), dir == SkPathDirection::kCW,
                                       static_cast<uint8_t>(start), flags);
    apply_ffi_to_shape(d, this);
}

void GrShape::simplifyLine(const SkPoint& p1, const SkPoint& p2, unsigned flags) {
    FfiShapeData d = shape_to_ffi(*this);
    skia_rs_ganesh_shape_simplify_line(&d, rs_pt(p1), rs_pt(p2), flags);
    apply_ffi_to_shape(d, this);
}

void GrShape::simplifyPoint(const SkPoint& point, unsigned flags) {
    FfiShapeData d = shape_to_ffi(*this);
    skia_rs_ganesh_shape_simplify_point(&d, rs_pt(point), flags);
    apply_ffi_to_shape(d, this);
}

bool GrShape::simplify(unsigned flags) {
    if (fType == Type::kPath) {
        bool wasClosed = this->simplifyPath(flags);
        FfiShapeData d = shape_to_ffi(*this);
        skia_rs_ganesh_shape_finalize_winding(&d, flags);
        this->setPathWindingParams(d.cw ? SkPathDirection::kCW : SkPathDirection::kCCW, d.start);
        return wasClosed;
    }
    FfiShapeData d = shape_to_ffi(*this);
    bool wasClosed = skia_rs_ganesh_shape_simplify_non_path(&d, flags);
    apply_ffi_to_shape(d, this);
    return wasClosed;
}

bool GrShape::conservativeContains(const SkRect& rect) const {
    if (this->isPath()) { return fPath.conservativelyContainsRect(rect); }
    if (this->isArc()) {
        if (fArc.fType == SkArc::Type::kWedge) {
            SkPath arc = this->asPath();
            return arc.conservativelyContainsRect(rect);
        }
        return false;
    }
    FfiShapeData d = shape_to_ffi(*this);
    return skia_rs_ganesh_shape_conservative_contains_rect(&d, rs_rect_ptr(&rect));
}

bool GrShape::conservativeContains(const SkPoint& point) const {
    if (this->isPath()) { return fPath.contains(point.fX, point.fY); }
    FfiShapeData d = shape_to_ffi(*this);
    return skia_rs_ganesh_shape_conservative_contains_point(&d, rs_pt(point));
}

bool GrShape::closed() const {
    if (this->isPath()) { return SkPathPriv::IsClosedSingleContour(fPath); }
    FfiShapeData d = shape_to_ffi(*this);
    return skia_rs_ganesh_shape_closed(&d);
}

bool GrShape::convex(bool simpleFill) const {
    switch (this->type()) {
        case Type::kEmpty:
        case Type::kRect:
        case Type::kRRect: return true;
        case Type::kPath: return (simpleFill || fPath.isLastContourClosed()) && fPath.isConvex();
        case Type::kArc: return SkPathPriv::DrawArcIsConvex(fArc.fSweepAngle, fArc.fType, simpleFill);
        case Type::kPoint:
        case Type::kLine: return false;
    }
    SkUNREACHABLE;
}

SkRect GrShape::bounds() const {
    if (this->isPath()) { return fPath.getBounds(); }
    FfiShapeData d = shape_to_ffi(*this);
    return sk_rect(skia_rs_ganesh_shape_bounds(&d));
}

uint32_t GrShape::segmentMask() const {
    if (this->isPath()) { return fPath.getSegmentMasks(); }
    FfiShapeData d = shape_to_ffi(*this);
    return skia_rs_ganesh_shape_segment_mask(&d);
}

SkPath GrShape::asPath(bool simpleFill) const {
    SkPathBuilder builder;
    if (!this->isPath() && !this->isArc()) {
        builder.setFillType(kDefaultFillType);
        if (fInverted) { builder.toggleInverseFillType(); }
    }
    switch (this->type()) {
        case Type::kEmpty: break;
        case Type::kPoint: builder.moveTo(fPoint);
            builder.lineTo(fPoint);
            break;
        case Type::kRect: builder.addRect(fRect, this->dir(), this->startIndex());
            break;
        case Type::kRRect: builder.addRRect(fRRect, this->dir(), this->startIndex());
            break;
        case Type::kPath: return fPath;
        case Type::kArc: {
            SkPath path = SkPathPriv::CreateDrawArcPath(fArc, simpleFill);
            if (fInverted) { path.toggleInverseFillType(); }
            return path;
        }
        case Type::kLine: builder.moveTo(fLine.fP1);
            builder.lineTo(fLine.fP2);
            break;
    }
    return builder.detach();
}

// 4. GrStyledShape
GrStyledShape& GrStyledShape::operator=(const GrStyledShape& that) {
    fShape      = that.fShape;
    fStyle      = that.fStyle;
    fGenID      = that.fGenID;
    fSimplified = that.fSimplified;
    fInheritedKey.reset(that.fInheritedKey.count());
    sk_careful_memcpy(fInheritedKey.get(), that.fInheritedKey.get(), sizeof(uint32_t) * fInheritedKey.count());
    if (that.fInheritedPathForListeners.has_value()) {
        fInheritedPathForListeners = *that.fInheritedPathForListeners;
    } else { fInheritedPathForListeners.reset(); }
    return *this;
}

GrStyledShape GrStyledShape::MakeFilled(const GrStyledShape& original, FillInversion inversion) {
    bool newIsInverted = skia_rs_ganesh_styled_apply_fill_inversion(
            original.fShape.inverted(), static_cast<int32_t>(inversion));
    if (original.style().isSimpleFill() && newIsInverted == original.fShape.inverted()) { return original; }
    GrStyledShape result;
    if (original.fInheritedPathForListeners.has_value()) {
        result.fInheritedPathForListeners = *original.fInheritedPathForListeners;
    }
    result.fShape = original.fShape;
    result.fGenID = original.fGenID;
    result.fShape.setInverted(newIsInverted);
    if (!original.style().isSimpleFill()) {
        result.simplify();
        result.fSimplified = true;
    }
    return result;
}

SkRect GrStyledShape::styledBounds() const {
    if (this->isEmpty() && !fStyle.hasNonDashPathEffect()) { return SkRect::MakeEmpty(); }
    SkRect bounds;
    fStyle.adjustBounds(&bounds, this->bounds());
    return bounds;
}

uint16_t GrStyledShape::unstyledKeySize() const {
    if (fInheritedKey.count()) { return SkTo<uint16_t>(fInheritedKey.count()); }
    size_t verbs = 0, pts = 0, conics = 0;
    if (fShape.isPath()) {
        verbs = fShape.path().countVerbs();
        pts = fShape.path().points().size();
        conics = fShape.path().conicWeights().size();
    }
    return skia_rs_ganesh_styled_unstyled_key_size(static_cast<uint8_t>(fShape.type()), fGenID, verbs, pts, conics);
}

void GrStyledShape::writeUnstyledKey(uint32_t* key) const {
    SkASSERT(this->unstyledKeySize());
    if (fInheritedKey.count()) {
        std::memcpy(key, fInheritedKey.get(), sizeof(uint32_t) * fInheritedKey.count());
        return;
    }
    if (fShape.isPath()) {
        *key++ = fShape.stateKey();
        const SkPath& path = fShape.path();
        SkSpan<const SkPathVerb> verbs = path.verbs();
        SkSpan<const SkPoint> points = path.points();
        SkSpan<const float> conics = path.conicWeights();
        int32_t dataKeySize = skia_rs_ganesh_styled_path_key_from_data_size(verbs.size(), points.size(), conics.size());
        if (dataKeySize >= 0) {
            skia_rs_ganesh_styled_write_path_key_from_data(reinterpret_cast<const uint8_t*>(verbs.data()), verbs.size(),
                    rs_pts(points.data()), points.size(), conics.data(), conics.size(),
                    key, static_cast<size_t>(dataKeySize));
        } else { std::memcpy(key, &fGenID, sizeof(uint64_t)); }
        return;
    }
    FfiShapeData d = shape_to_ffi(fShape);
    skia_rs_ganesh_styled_write_non_path_unstyled_key(&d, key, this->unstyledKeySize());
}

void GrStyledShape::setInheritedKey(const GrStyledShape& parent, GrStyle::Apply apply, SkScalar scale) {
    static constexpr int kInheritedKeyLimit = 1024;
    SkASSERT(!fInheritedKey.count());
    if (fShape.isPath()) {
        int parentCnt = parent.fInheritedKey.count();
        bool useParentGeoKey = !parentCnt;
        if (useParentGeoKey) {
            parentCnt = parent.unstyledKeySize();
            if (!parentCnt) {
                fGenID = 0;
                return;
            }
        }
        uint32_t styleKeyFlags = 0;
        if (parent.knownToBeClosed()) { styleKeyFlags |= GrStyle::kClosed_KeyFlag; }
        if (parent.asLine(nullptr, nullptr)) { styleKeyFlags |= GrStyle::kNoJoins_KeyFlag; }
        int styleCnt = GrStyle::KeySize(parent.fStyle, apply, styleKeyFlags);
        if (styleCnt < 0 || parentCnt + styleCnt > kInheritedKeyLimit) {
            fGenID = 0;
            return;
        }
        fInheritedKey.reset(parentCnt + styleCnt);
        if (useParentGeoKey) {
            parent.writeUnstyledKey(fInheritedKey.get());
        } else { std::memcpy(fInheritedKey.get(), parent.fInheritedKey.get(), parentCnt * sizeof(uint32_t)); }
        GrStyle::WriteKey(fInheritedKey.get() + parentCnt, parent.fStyle, apply, scale, styleKeyFlags);
    }
}

const SkPath* GrStyledShape::originalPathForListeners() const {
    if (fInheritedPathForListeners.has_value()) {
        return &fInheritedPathForListeners.value();
    } else if (fShape.isPath() && !fShape.path().isVolatile()) { return &fShape.path(); }
    return nullptr;
}

void GrStyledShape::addGenIDChangeListener(sk_sp<SkIDChangeListener> listener) const {
    if (const auto* lp = this->originalPathForListeners()) {
        SkPathPriv::AddGenIDChangeListener(*lp, std::move(listener));
    }
}

GrStyledShape GrStyledShape::MakeArc(const SkArc& arc, const GrStyle& style, DoSimplify doSimplify) {
    GrStyledShape result;
    result.fShape.setArc(SkArc::Make(arc.fOval.makeSorted(), arc.fStartAngle, arc.fSweepAngle, arc.fType));
    result.fStyle = style;
    if (doSimplify == DoSimplify::kYes) { result.simplify(); }
    return result;
}

GrStyledShape::GrStyledShape(const GrStyledShape& that) : fShape(that.fShape), fStyle(that.fStyle)
        , fGenID(that.fGenID), fSimplified(that.fSimplified) {
    fInheritedKey.reset(that.fInheritedKey.count());
    sk_careful_memcpy(fInheritedKey.get(), that.fInheritedKey.get(), sizeof(uint32_t) * fInheritedKey.count());
    if (that.fInheritedPathForListeners.has_value()) { fInheritedPathForListeners = *that.fInheritedPathForListeners; }
}

GrStyledShape::GrStyledShape(const GrStyledShape& parent, GrStyle::Apply apply, SkScalar scale) {
    SkASSERT(scale > 0 && std::isfinite(scale));
    if (!parent.style().applies() || (GrStyle::Apply::kPathEffectOnly == apply && !parent.style().pathEffect())) {
        *this = parent;
        return;
    }
    SkPathEffect* pe = parent.fStyle.pathEffect();
    std::optional<SkPath> tmpPath;
    const GrStyledShape* parentForKey = &parent;
    std::optional<GrStyledShape> tmpParent;
    fShape.setPath(SkPath());
    if (pe) {
        const SkPath* srcForPathEffect;
        if (parent.fShape.isPath()) {
            srcForPathEffect = &parent.fShape.path();
        } else { srcForPathEffect = &tmpPath.emplace(parent.asPath()); }
        SkStrokeRec strokeRec = parent.fStyle.strokeRec();
        if (!parent.fStyle.applyPathEffectToPath(&fShape.path(), &strokeRec, *srcForPathEffect, scale)) {
            tmpParent.emplace(*srcForPathEffect, GrStyle(strokeRec, nullptr));
            *this = tmpParent->applyStyle(apply, scale);
            return;
        }
        SkASSERT(scale == strokeRec.getResScale());
        if (GrStyle::Apply::kPathEffectAndStrokeRec == apply && strokeRec.needToApply()) {
            tmpParent.emplace(fShape.path(), GrStyle(strokeRec, nullptr));
            tmpParent->setInheritedKey(parent, GrStyle::Apply::kPathEffectOnly, scale);
            if (!tmpPath.has_value()) { tmpPath.emplace(); }
            tmpPath = tmpParent->asPath();
            SkStrokeRec::InitStyle fillOrHairline;
            if (tmpParent->style().applies()) {
                SkAssertResult(tmpParent->style().applyToPath(&fShape.path(), &fillOrHairline, tmpPath.value(), scale));
            } else if (tmpParent->style().isSimpleFill()) {
                fillOrHairline = SkStrokeRec::kFill_InitStyle;
            } else {
                SkASSERT(tmpParent->style().isSimpleHairline());
                fillOrHairline = SkStrokeRec::kHairline_InitStyle;
            }
            fStyle.resetToInitStyle(fillOrHairline);
            parentForKey = &tmpParent.value();
        } else { fStyle = GrStyle(strokeRec, nullptr); }
    } else {
        const SkPath* srcForParentStyle;
        if (parent.fShape.isPath()) {
            srcForParentStyle = &parent.fShape.path();
        } else { srcForParentStyle = &tmpPath.emplace(parent.asPath()); }
        SkStrokeRec::InitStyle fillOrHairline;
        SkASSERT(parent.fStyle.applies());
        SkASSERT(!parent.fStyle.pathEffect());
        SkAssertResult(parent.fStyle.applyToPath(&fShape.path(), &fillOrHairline, *srcForParentStyle, scale));
        fStyle.resetToInitStyle(fillOrHairline);
    }
    if (parent.fInheritedPathForListeners.has_value()) {
        fInheritedPathForListeners = *parent.fInheritedPathForListeners;
    } else if (parent.fShape.isPath() && !parent.fShape.path().isVolatile()) {
        fInheritedPathForListeners = parent.fShape.path();
    }
    this->simplify();
    this->setInheritedKey(*parentForKey, apply, scale);
}

bool GrStyledShape::asRRect(SkRRect* rrect, bool* inverted) const {
    if (!fShape.isRRect() && !fShape.isRect()) { return false; }
    if (rrect) { *rrect = fShape.isRect() ? SkRRect::MakeRect(fShape.rect()) : fShape.rrect(); }
    if (inverted) { *inverted = fShape.inverted(); }
    return true;
}

bool GrStyledShape::asLine(SkPoint pts[2], bool* inverted) const {
    if (!fShape.isLine()) { return false; }
    if (pts) {
        pts[0] = fShape.line().fP1;
        pts[1] = fShape.line().fP2;
    }
    if (inverted) { *inverted = fShape.inverted(); }
    return true;
}

bool GrStyledShape::asNestedRects(SkRect rects[2]) const {
    if (!fShape.isPath()) { return false; }
    if (fShape.path().isInverseFillType()) { return false; }
    SkPathDirection dirs[2];
    if (!SkPathPriv::IsNestedFillRects(fShape.path(), rects, dirs)) { return false; }
    if (SkPathFillType::kWinding == fShape.path().getFillType() && dirs[0] == dirs[1]) { return false; }
    return skia_rs_ganesh_styled_check_nested_rects_margins(rs_rect_ptr(&rects[0]), rs_rect_ptr(&rects[1]));
}

namespace {
class AutoRestoreInverseness {
public: SK_ONLY_STACK_ALLOCATABLE;
    AutoRestoreInverseness(GrShape* shape, const GrStyle& style)
            : fShape(shape), fInverted(!style.isDashed() && fShape->inverted()) {}
    ~AutoRestoreInverseness() {
        fShape->setInverted(fInverted);
        SkASSERT(!fShape->isPath() || fInverted == fShape->path().isInverseFillType());
    }
private: GrShape* fShape;
    bool fInverted;
};
} // namespace

void GrStyledShape::simplify() {
    AutoRestoreInverseness ari(&fShape, fStyle);
    unsigned simplifyFlags = skia_rs_ganesh_styled_simplify_flags(fStyle.isSimpleFill(), fStyle.hasPathEffect(),
            fShape.isArc(), static_cast<int32_t>(fStyle.strokeRec().getCap()));
    GrShape::Type oldType = fShape.type();
    fClosed = fShape.simplify(simplifyFlags);
    fSimplified = oldType != fShape.type();
    if (fShape.isPath()) {
        if (fInheritedKey.count() || fShape.path().isVolatile()) {
            fGenID = 0;
        } else { fGenID = fShape.path().getGenerationID(); }
        if (!fStyle.hasNonDashPathEffect() && (fStyle.strokeRec().getStyle() == SkStrokeRec::kStroke_Style ||
             fStyle.strokeRec().getStyle() == SkStrokeRec::kHairline_Style || fShape.path().isConvex())) {
            fShape.path().setFillType(GrShape::kDefaultFillType);
        }
    } else {
        fInheritedKey.reset(0);
        fInheritedPathForListeners.reset();
        this->simplifyStroke();
    }
}

void GrStyledShape::simplifyStroke() {
    AutoRestoreInverseness ari(&fShape, fStyle);
    FfiShapeData d = shape_to_ffi(fShape);
    const SkScalar* dashIntervals = fStyle.isDashed() ? fStyle.dashIntervals() : nullptr;
    size_t dashCount = fStyle.isDashed() ? static_cast<size_t>(fStyle.dashIntervalCnt()) : 0;
    SimplifyStrokeResult res = skia_rs_ganesh_styled_simplify_stroke(&d, fStyle.hasPathEffect(),
            fStyle.hasNonDashPathEffect(), fStyle.isDashed(), dashIntervals, dashCount, fStyle.isSimpleFill(),
            static_cast<int32_t>(fStyle.strokeRec().getStyle()), fStyle.strokeRec().getWidth(),
            static_cast<int32_t>(fStyle.strokeRec().getCap()), static_cast<int32_t>(fStyle.strokeRec().getJoin()),
            fStyle.strokeRec().getMiter(), fClosed);
    if (res.drop_path_effect) {
        fStyle = GrStyle(fStyle.strokeRec(), nullptr);
        fClosed = res.new_closed;
    }
    if (res.set_stroke_only) {
        SkStrokeRec rec = fStyle.strokeRec();
        rec.setStrokeStyle(fStyle.strokeRec().getWidth(), false);
        fStyle = GrStyle(rec, nullptr);
    }
    if (res.set_stroke_params) {
        SkStrokeRec rec = fStyle.strokeRec();
        rec.setStrokeParams(static_cast<SkPaint::Cap>(res.new_cap), static_cast<SkPaint::Join>(res.new_join),
                            fStyle.strokeRec().getMiter());
        fStyle = GrStyle(rec, nullptr);
    }
    if (res.shape_changed) { apply_ffi_to_shape(d, &fShape); }
    if (res.set_simple_fill) { fStyle = GrStyle::SimpleFill(); }
    if (res.simplified) { fSimplified = true; }
}
