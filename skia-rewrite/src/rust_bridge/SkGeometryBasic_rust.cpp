/*
 * Safe Rust bridge for Layer 1.2 skia-rs-geometry (Batch 1):
 *   SkPoint, SkPoint3, SkRect / SkIRect / SkRectPriv,
 *   SkRSXform, SkMatrixInvert, SkM44, SkVertState.
 */

#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkRect.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFloatingPoint.h"
#include "src/core/SkMatrixInvert.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkPointPriv.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkStringUtils.h"
#include "src/core/SkVertState.h"
#include "src/core/SkVx.h"
#include "src/rust_bridge/gen/skia_rs_geometry.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>

static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkPoint3) == 12);
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkRSXform) == 16);
static_assert(sizeof(SkV3) == sizeof(V3));
static_assert(sizeof(SkV4) == sizeof(V4));
static_assert(sizeof(SkM44) == 64);

namespace {
inline SkiaRsPoint to_rs(SkPoint p) { return std::bit_cast<SkiaRsPoint>(p); }
inline SkiaRsPoint* to_rs(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
inline const SkiaRsPoint* to_rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
inline Point3* to_rs(SkPoint3* p) { return reinterpret_cast<Point3*>(p); }
inline IRect* to_rs(SkIRect* r) { return reinterpret_cast<IRect*>(r); }
inline const IRect* to_rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
inline Rect* to_rs(SkRect* r) { return reinterpret_cast<Rect*>(r); }
inline const Rect* to_rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
inline const RSXform* to_rs(const SkRSXform* x) { return reinterpret_cast<const RSXform*>(x); }
inline M44* to_rs(SkM44* m) { return reinterpret_cast<M44*>(m); }
inline const M44* to_rs(const SkM44* m) { return reinterpret_cast<const M44*>(m); }
inline V3 to_rs(SkV3 v) { return std::bit_cast<V3>(v); }
inline const V3* to_rs(const SkV3* v) { return reinterpret_cast<const V3*>(v); }
}  // namespace

// --- SkPoint ---

void SkPoint::scale(float scale, SkPoint* dst) const {
    SkASSERT(dst);
    dst->set(fX * scale, fY * scale);
}

bool SkPoint::normalize() { return skia_rs_point_set_length(to_rs(this), fX, fY, 1.0f); }
bool SkPoint::setNormalize(float x, float y) { return skia_rs_point_set_length(to_rs(this), x, y, 1.0f); }
bool SkPoint::setLength(float length) { return skia_rs_point_set_length(to_rs(this), fX, fY, length); }
bool SkPoint::setLength(float x, float y, float length) { return skia_rs_point_set_length(to_rs(this), x, y, length); }
float SkPoint::Normalize(SkPoint* pt) { return skia_rs_point_normalize_with_length(to_rs(pt)); }
float SkPoint::Length(float dx, float dy) { return skia_rs_point_length(dx, dy); }
bool SkPointPriv::SetLengthFast(SkPoint* pt, float length) {
    return skia_rs_point_set_length(to_rs(pt), pt->fX, pt->fY, length);
}

float SkPointPriv::DistanceToLineBetweenSqd(const SkPoint& pt, const SkPoint& a,
                                            const SkPoint& b, Side* side) {
    int32_t s = 0;
    float d2 = skia_rs_point_distance_to_line_between_sqd(
            to_rs(pt), to_rs(a), to_rs(b), side ? &s : nullptr);
    if (side) { *side = static_cast<Side>(s); }
    return d2;
}

float SkPointPriv::DistanceToLineSegmentBetweenSqd(const SkPoint& pt, const SkPoint& a,
                                                   const SkPoint& b) {
    return skia_rs_point_distance_to_line_segment_between_sqd(to_rs(pt), to_rs(a), to_rs(b));
}

// --- SkPoint3 ---

SkScalar SkPoint3::Length(SkScalar x, SkScalar y, SkScalar z) { return skia_rs_point3_length(x, y, z); }
bool SkPoint3::normalize() { return skia_rs_point3_normalize(to_rs(this)); }

// --- SkIRect & SkRect ---

bool SkIRect::intersect(const SkIRect& a, const SkIRect& b) {
    return skia_rs_irect_intersect(to_rs(this), to_rs(&a), to_rs(&b));
}

void SkIRect::join(const SkIRect& r) { skia_rs_irect_join(to_rs(this), to_rs(&r)); }

std::optional<SkRect> SkRect::Bounds(SkSpan<const SkPoint> points) {
    SkRect out;
    if (skia_rs_rect_bounds(to_rs(points.data()), points.size(), to_rs(&out))) {
        return out;
    }
    return {};
}

bool SkRect::setBoundsCheck(SkSpan<const SkPoint> pts) {
    if (skia_rs_rect_bounds(to_rs(pts.data()), pts.size(), to_rs(this))) {
        return true;
    }
    *this = MakeEmpty();
    return false;
}

void SkRect::setBoundsNoCheck(SkSpan<const SkPoint> pts) {
    if (!skia_rs_rect_bounds(to_rs(pts.data()), pts.size(), to_rs(this))) {
        this->setLTRB(SK_FloatNaN, SK_FloatNaN, SK_FloatNaN, SK_FloatNaN);
    }
}

bool SkRect::intersect(const SkRect& r) { return skia_rs_rect_intersect(to_rs(this), to_rs(&r)); }
bool SkRect::intersect(const SkRect& a, const SkRect& b) {
    return skia_rs_rect_intersect_pair(to_rs(this), to_rs(&a), to_rs(&b));
}
void SkRect::join(const SkRect& r) { skia_rs_rect_join(to_rs(this), to_rs(&r)); }

static const char* set_scalar_rect_dump(SkString* storage, float value, SkScalarAsStringType asType) {
    storage->reset();
    SkAppendScalar(storage, value, asType);
    return storage->c_str();
}

SkString SkRect::dumpToString(bool asHex) const {
    SkScalarAsStringType asType = asHex ? kHex_SkScalarAsStringType : kDec_SkScalarAsStringType;
    SkString line;
    if (asHex) {
        SkString tmp;
        line.printf( "SkRect::MakeLTRB(%s, /* %f */\n", set_scalar_rect_dump(&tmp, fLeft, asType), fLeft);
        line.appendf("                 %s, /* %f */\n", set_scalar_rect_dump(&tmp, fTop, asType), fTop);
        line.appendf("                 %s, /* %f */\n", set_scalar_rect_dump(&tmp, fRight, asType), fRight);
        line.appendf("                 %s  /* %f */);", set_scalar_rect_dump(&tmp, fBottom, asType), fBottom);
    } else {
        SkString strL, strT, strR, strB;
        SkAppendScalarDec(&strL, fLeft);
        SkAppendScalarDec(&strT, fTop);
        SkAppendScalarDec(&strR, fRight);
        SkAppendScalarDec(&strB, fBottom);
        line.printf("SkRect::MakeLTRB(%s, %s, %s, %s);",
                    strL.c_str(), strT.c_str(), strR.c_str(), strB.c_str());
    }
    return line;
}

void SkRect::dump(bool asHex) const {
    SkDebugf("%s\n", this->dumpToString(asHex).c_str());
}

bool SkRectPriv::Subtract(const SkRect& a, const SkRect& b, SkRect* out) {
    return skia_rs_rect_subtract(to_rs(&a), to_rs(&b), to_rs(out));
}

bool SkRectPriv::Subtract(const SkIRect& a, const SkIRect& b, SkIRect* out) {
    return skia_rs_irect_subtract(to_rs(&a), to_rs(&b), to_rs(out));
}

bool SkRectPriv::QuadContainsRect(const SkMatrix& m,
                                  const SkIRect& a,
                                  const SkIRect& b,
                                  float tol) {
    return QuadContainsRect(SkM44(m), SkRect::Make(a), SkRect::Make(b), tol);
}

bool SkRectPriv::QuadContainsRect(const SkM44& m, const SkRect& a, const SkRect& b, float tol) {
    return all(QuadContainsRectMask(m, a, b, tol));
}

skvx::int4 SkRectPriv::QuadContainsRectMask(const SkM44& m,
                                            const SkRect& a,
                                            const SkRect& b,
                                            float tol) {
    SkDEBUGCODE(SkM44 inverse;)
    SkASSERT(m.invert(&inverse));
    int32_t mask[4];
    skia_rs_rect_quad_contains_rect_mask(to_rs(&m), to_rs(&a), to_rs(&b), tol, mask);
    return skvx::int4::Load(mask);
}

SkIRect SkRectPriv::ClosestDisjointEdge(const SkIRect& src, const SkIRect& dst) {
    return std::bit_cast<SkIRect>(skia_rs_irect_closest_disjoint_edge(to_rs(&src), to_rs(&dst)));
}

// --- SkRSXform ---

void SkRSXform::toQuad(SkScalar width, SkScalar height, SkPoint quad[4]) const {
    skia_rs_rsxform_to_quad(to_rs(this), width, height, to_rs(quad));
}

void SkRSXform::toTriStrip(SkScalar width, SkScalar height, SkPoint strip[4]) const {
    skia_rs_rsxform_to_tri_strip(to_rs(this), width, height, to_rs(strip));
}

// --- SkMatrixInvert ---

SkScalar SkInvert2x2Matrix(const SkScalar inMatrix[4], SkScalar outMatrix[4]) {
    return skia_rs_invert_2x2_matrix(inMatrix, outMatrix);
}

SkScalar SkInvert3x3Matrix(const SkScalar inMatrix[9], SkScalar outMatrix[9]) {
    return skia_rs_invert_3x3_matrix(inMatrix, outMatrix);
}

SkScalar SkInvert4x4Matrix(const SkScalar inMatrix[16], SkScalar outMatrix[16]) {
    return skia_rs_invert_4x4_matrix(inMatrix, outMatrix);
}

// --- SkM44 ---

bool SkM44::operator==(const SkM44& other) const { return skia_rs_m44_eq(to_rs(this), to_rs(&other)); }
void SkM44::getRowMajor(SkScalar v[]) const { skia_rs_m44_get_row_major(to_rs(this), v); }
SkM44& SkM44::setConcat(const SkM44& a, const SkM44& b) { skia_rs_m44_set_concat(to_rs(this), to_rs(&a), to_rs(&b)); return *this; }
SkM44& SkM44::preConcat(const SkMatrix& b) { float mat[9]; b.get9(mat); skia_rs_m44_pre_concat_m33(to_rs(this), mat); return *this; }
SkM44& SkM44::preTranslate(SkScalar x, SkScalar y, SkScalar z) { skia_rs_m44_pre_translate(to_rs(this), x, y, z); return *this; }
SkM44& SkM44::postTranslate(SkScalar x, SkScalar y, SkScalar z) { skia_rs_m44_post_translate(to_rs(this), x, y, z); return *this; }
SkM44& SkM44::preScale(SkScalar x, SkScalar y) { skia_rs_m44_pre_scale_xy(to_rs(this), x, y); return *this; }
SkM44& SkM44::preScale(SkScalar x, SkScalar y, SkScalar z) { skia_rs_m44_pre_scale_xyz(to_rs(this), x, y, z); return *this; }
SkV4 SkM44::map(float x, float y, float z, float w) const { return std::bit_cast<SkV4>(skia_rs_m44_map(to_rs(this), x, y, z, w)); }
SkRect SkMatrixPriv::MapRect(const SkM44& m, const SkRect& src) { return std::bit_cast<SkRect>(skia_rs_m44_map_rect(to_rs(&m), to_rs(&src))); }
void SkM44::normalizePerspective() { skia_rs_m44_normalize_perspective(to_rs(this)); }
bool SkM44::invert(SkM44* inverse) const { return skia_rs_m44_invert(to_rs(this), to_rs(inverse)); }
SkM44 SkM44::transpose() const { SkM44 t(kUninitialized_Constructor); skia_rs_m44_transpose(to_rs(this), to_rs(&t)); return t; }
SkM44& SkM44::setRotateUnitSinCos(SkV3 axis, SkScalar s, SkScalar c) { skia_rs_m44_set_rotate_unit_sin_cos(to_rs(this), to_rs(axis), s, c); return *this; }
SkM44& SkM44::setRotate(SkV3 axis, SkScalar rad) { skia_rs_m44_set_rotate(to_rs(this), to_rs(axis), rad); return *this; }

void SkM44::dump() const {
    SkDebugf("|%g %g %g %g|\n|%g %g %g %g|\n|%g %g %g %g|\n|%g %g %g %g|\n",
             fMat[0], fMat[4], fMat[8],  fMat[12], fMat[1], fMat[5], fMat[9],  fMat[13],
             fMat[2], fMat[6], fMat[10], fMat[14], fMat[3], fMat[7], fMat[11], fMat[15]);
}

SkM44 SkM44::RectToRect(const SkRect& src, const SkRect& dst) {
    SkM44 m(kUninitialized_Constructor); skia_rs_m44_rect_to_rect(to_rs(&src), to_rs(&dst), to_rs(&m)); return m;
}
SkM44 SkM44::LookAt(const SkV3& eye, const SkV3& center, const SkV3& up) {
    SkM44 m(kUninitialized_Constructor); skia_rs_m44_look_at(to_rs(&eye), to_rs(&center), to_rs(&up), to_rs(&m)); return m;
}
SkM44 SkM44::Perspective(float near, float far, float angle) {
    SkASSERT(far > near); SkASSERT(angle * 0.5f != 0);
    SkM44 m(kUninitialized_Constructor); skia_rs_m44_perspective(near, far, angle, to_rs(&m)); return m;
}

// --- SkVertState ---

bool VertState::Triangles(VertState* state) {
    return skia_rs_vert_state_step(
            0, nullptr, state->fCount, &state->fCurrIndex, &state->f0, &state->f1, &state->f2);
}

bool VertState::TrianglesX(VertState* state) {
    return skia_rs_vert_state_step(
            0, state->fIndices, state->fCount, &state->fCurrIndex, &state->f0, &state->f1, &state->f2);
}

bool VertState::TriangleStrip(VertState* state) {
    return skia_rs_vert_state_step(
            1, nullptr, state->fCount, &state->fCurrIndex, &state->f0, &state->f1, &state->f2);
}

bool VertState::TriangleStripX(VertState* state) {
    return skia_rs_vert_state_step(
            1, state->fIndices, state->fCount, &state->fCurrIndex, &state->f0, &state->f1, &state->f2);
}

bool VertState::TriangleFan(VertState* state) {
    return skia_rs_vert_state_step(
            2, nullptr, state->fCount, &state->fCurrIndex, &state->f0, &state->f1, &state->f2);
}

bool VertState::TriangleFanX(VertState* state) {
    return skia_rs_vert_state_step(
            2, state->fIndices, state->fCount, &state->fCurrIndex, &state->f0, &state->f1, &state->f2);
}

VertState::Proc VertState::chooseProc(SkVertices::VertexMode mode) {
    switch (mode) {
        case SkVertices::kTriangles_VertexMode:
            return fIndices ? TrianglesX : Triangles;
        case SkVertices::kTriangleStrip_VertexMode:
            return fIndices ? TriangleStripX : TriangleStrip;
        case SkVertices::kTriangleFan_VertexMode:
            return fIndices ? TriangleFanX : TriangleFan;
        default:
            return nullptr;
    }
}
