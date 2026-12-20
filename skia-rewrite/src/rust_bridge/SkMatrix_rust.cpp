/*
 * Safe Rust bridge for src/core/SkMatrix.cpp (Layer 1.2 skia-rs-geometry).
 */

#include "include/core/SkMatrix.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTo.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkMatrixUtils.h"
#include "src/core/SkSamplingPriv.h"
#include "src/rust_bridge/gen/skia_rs_geometry.h"
#include "src/rust_bridge/gen/skia_rs_matrix_rrect.h"

#include <algorithm>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkISize) == sizeof(ISize));

namespace {
inline Matrix* rs(SkMatrix* m) { return reinterpret_cast<Matrix*>(m); }
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
#define SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
inline const Matrix* rs(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline Rect* rs(SkRect* r) { return reinterpret_cast<Rect*>(r); }
#ifndef SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
#define SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
inline const Rect* rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_d7fee8
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_d7fee8
inline SkiaRsPoint rs(SkPoint p) { return std::bit_cast<SkiaRsPoint>(p); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
inline SkiaRsPoint* rs(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
inline const SkiaRsPoint* rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
inline Point3* rs(SkPoint3* p) { return reinterpret_cast<Point3*>(p); }
inline Size* rs(SkSize* s) { return reinterpret_cast<Size*>(s); }
inline const RSXform* rs(const SkRSXform* x) { return reinterpret_cast<const RSXform*>(x); }
inline ISize rs(SkISize s) { return std::bit_cast<ISize>(s); }
template <typename S, typename T> int min_count(SkSpan<S> a, SkSpan<T> b) {
    return SkToInt(std::min(a.size(), b.size()));
}
}  // namespace

void SkMatrix::doNormalizePerspective() { skia_rs_matrix_do_normalize_perspective(rs(this)); }
SkMatrix& SkMatrix::reset() { skia_rs_matrix_reset(rs(this)); return *this; }
SkMatrix& SkMatrix::set9(const SkScalar buffer[9]) { skia_rs_matrix_set9(rs(this), buffer); return *this; }
SkMatrix& SkMatrix::setAffine(const SkScalar buffer[6]) { skia_rs_matrix_set_affine(rs(this), buffer); return *this; }
uint8_t SkMatrix::computePerspectiveTypeMask() const { return skia_rs_matrix_compute_perspective_type_mask(rs(this)); }
uint8_t SkMatrix::computeTypeMask() const { return skia_rs_matrix_compute_type_mask(rs(this)); }
bool operator==(const SkMatrix& a, const SkMatrix& b) { return skia_rs_matrix_eq(rs(&a), rs(&b)); }
bool SkMatrix::isSimilarity(SkScalar tol) const { return skia_rs_matrix_is_similarity(rs(this), tol); }
bool SkMatrix::preservesRightAngles(SkScalar tol) const { return skia_rs_matrix_preserves_right_angles(rs(this), tol); }

SkMatrix& SkMatrix::setTranslate(SkScalar dx, SkScalar dy) { skia_rs_matrix_set_translate(rs(this), dx, dy); return *this; }
SkMatrix& SkMatrix::preTranslate(SkScalar dx, SkScalar dy) { skia_rs_matrix_pre_translate(rs(this), dx, dy); return *this; }
SkMatrix& SkMatrix::postTranslate(SkScalar dx, SkScalar dy) { skia_rs_matrix_post_translate(rs(this), dx, dy); return *this; }
SkMatrix& SkMatrix::setScale(SkScalar sx, SkScalar sy, SkScalar px, SkScalar py) { skia_rs_matrix_set_scale_pivot(rs(this), sx, sy, px, py); return *this; }
SkMatrix& SkMatrix::setScale(SkScalar sx, SkScalar sy) { skia_rs_matrix_set_scale(rs(this), sx, sy); return *this; }
SkMatrix& SkMatrix::preScale(SkScalar sx, SkScalar sy, SkScalar px, SkScalar py) { skia_rs_matrix_pre_scale_pivot(rs(this), sx, sy, px, py); return *this; }
SkMatrix& SkMatrix::preScale(SkScalar sx, SkScalar sy) { skia_rs_matrix_pre_scale(rs(this), sx, sy); return *this; }
SkMatrix& SkMatrix::postScale(SkScalar sx, SkScalar sy, SkScalar px, SkScalar py) { skia_rs_matrix_post_scale_pivot(rs(this), sx, sy, px, py); return *this; }
SkMatrix& SkMatrix::postScale(SkScalar sx, SkScalar sy) { skia_rs_matrix_post_scale(rs(this), sx, sy); return *this; }
bool SkMatrix::postIDiv(int divx, int divy) { return skia_rs_matrix_post_idiv(rs(this), divx, divy); }

SkMatrix& SkMatrix::setSinCos(SkScalar s, SkScalar c, SkScalar px, SkScalar py) { skia_rs_matrix_set_sin_cos_pivot(rs(this), s, c, px, py); return *this; }
SkMatrix& SkMatrix::setRSXform(const SkRSXform& xform) { skia_rs_matrix_set_rsxform(rs(this), rs(&xform)); return *this; }
SkMatrix& SkMatrix::setSinCos(SkScalar s, SkScalar c) { skia_rs_matrix_set_sin_cos(rs(this), s, c); return *this; }
SkMatrix& SkMatrix::setRotate(SkScalar d, SkScalar px, SkScalar py) { skia_rs_matrix_set_rotate_pivot(rs(this), d, px, py); return *this; }
SkMatrix& SkMatrix::setRotate(SkScalar d) { skia_rs_matrix_set_rotate(rs(this), d); return *this; }
SkMatrix& SkMatrix::preRotate(SkScalar d, SkScalar px, SkScalar py) { skia_rs_matrix_pre_rotate_pivot(rs(this), d, px, py); return *this; }
SkMatrix& SkMatrix::preRotate(SkScalar d) { skia_rs_matrix_pre_rotate(rs(this), d); return *this; }
SkMatrix& SkMatrix::postRotate(SkScalar d, SkScalar px, SkScalar py) { skia_rs_matrix_post_rotate_pivot(rs(this), d, px, py); return *this; }
SkMatrix& SkMatrix::postRotate(SkScalar d) { skia_rs_matrix_post_rotate(rs(this), d); return *this; }
SkMatrix& SkMatrix::setSkew(SkScalar sx, SkScalar sy, SkScalar px, SkScalar py) { skia_rs_matrix_set_skew_pivot(rs(this), sx, sy, px, py); return *this; }
SkMatrix& SkMatrix::setSkew(SkScalar sx, SkScalar sy) { skia_rs_matrix_set_skew(rs(this), sx, sy); return *this; }
SkMatrix& SkMatrix::preSkew(SkScalar sx, SkScalar sy, SkScalar px, SkScalar py) { skia_rs_matrix_pre_skew_pivot(rs(this), sx, sy, px, py); return *this; }
SkMatrix& SkMatrix::preSkew(SkScalar sx, SkScalar sy) { skia_rs_matrix_pre_skew(rs(this), sx, sy); return *this; }
SkMatrix& SkMatrix::postSkew(SkScalar sx, SkScalar sy, SkScalar px, SkScalar py) { skia_rs_matrix_post_skew_pivot(rs(this), sx, sy, px, py); return *this; }
SkMatrix& SkMatrix::postSkew(SkScalar sx, SkScalar sy) { skia_rs_matrix_post_skew(rs(this), sx, sy); return *this; }

SkMatrix SkMatrix::ScaleTranslate(float sx, float sy, float tx, float ty) {
    SkMatrix out; skia_rs_matrix_scale_translate(sx, sy, tx, ty, rs(&out)); return out;
}
std::optional<SkMatrix> SkMatrix::Rect2Rect(const SkRect& src, const SkRect& dst, ScaleToFit stf) {
    SkMatrix out;
    return skia_rs_matrix_rect_to_rect(rs(&src), rs(&dst), static_cast<int32_t>(stf), rs(&out))
            ? std::optional<SkMatrix>(out) : std::nullopt;
}
SkMatrix& SkMatrix::setConcat(const SkMatrix& a, const SkMatrix& b) {
    (void)a.getType(); (void)b.getType();
    skia_rs_matrix_set_concat(rs(this), rs(&a), rs(&b));
    return *this;
}
SkMatrix& SkMatrix::preConcat(const SkMatrix& mat) { skia_rs_matrix_pre_concat(rs(this), rs(&mat)); return *this; }
SkMatrix& SkMatrix::postConcat(const SkMatrix& mat) { skia_rs_matrix_post_concat(rs(this), rs(&mat)); return *this; }
void SkMatrix::SetAffineIdentity(SkScalar affine[6]) { skia_rs_matrix_set_affine_identity(affine); }
bool SkMatrix::asAffine(SkScalar affine[6]) const { return skia_rs_matrix_as_affine(rs(this), affine); }
void SkMatrix::mapPoints(SkSpan<SkPoint> dst, SkSpan<const SkPoint> src) const {
    const int count = min_count(dst, src);
    if (count <= 0) {
        return;
    }
    const TypeMask mask = this->getType();
    if (mask == kIdentity_Mask) {
        if (dst.data() != src.data()) {
            memcpy(dst.data(), src.data(), static_cast<size_t>(count) * sizeof(SkPoint));
        }
        return;
    }
    int proc_kind;
    if (mask & kPerspective_Mask) {
        proc_kind = 4;
    } else if (mask & kAffine_Mask) {
        proc_kind = 3;
    } else if (mask & kScale_Mask) {
        proc_kind = 2;
    } else {
        proc_kind = 1;
    }
    skia_rs_geometry_map_pts_proc(proc_kind, rs(this), rs(dst.data()), rs(src.data()), count);
}
void SkMatrix::ComputeInv(SkScalar dst[9], const SkScalar src[9], double invDet, bool isPersp) {
    skia_rs_matrix_compute_inv(dst, src, invDet, isPersp);
}
std::optional<SkMatrix> SkMatrix::invert() const {
    (void)this->getType();
    SkMatrix out;
    return skia_rs_matrix_invert(rs(this), rs(&out)) ? std::optional<SkMatrix>(out) : std::nullopt;
}
SkPoint SkMatrix::mapPointPerspective(SkPoint p) const {
    return std::bit_cast<SkPoint>(skia_rs_matrix_map_point_perspective(rs(this), rs(p)));
}

void SkMatrix::Identity_pts(const SkMatrix&, SkPoint dst[], const SkPoint src[], int c) {
    if (dst != src && c > 0) {
        memcpy(dst, src, static_cast<size_t>(c) * sizeof(SkPoint));
    }
}
void SkMatrix::Trans_pts(const SkMatrix& m, SkPoint dst[], const SkPoint src[], int c) { skia_rs_geometry_map_pts_proc(1, rs(&m), rs(dst), rs(src), c); }
void SkMatrix::Scale_pts(const SkMatrix& m, SkPoint dst[], const SkPoint src[], int c) { skia_rs_geometry_map_pts_proc(2, rs(&m), rs(dst), rs(src), c); }
void SkMatrix::Affine_vpts(const SkMatrix& m, SkPoint dst[], const SkPoint src[], int c) { skia_rs_geometry_map_pts_proc(3, rs(&m), rs(dst), rs(src), c); }
void SkMatrix::Persp_pts(const SkMatrix& m, SkPoint dst[], const SkPoint src[], int c) { skia_rs_geometry_map_pts_proc(4, rs(&m), rs(dst), rs(src), c); }

const SkMatrix::MapPtsProc SkMatrix::gMapPtsProcs[] = {
    SkMatrix::Identity_pts, SkMatrix::Trans_pts, SkMatrix::Scale_pts, SkMatrix::Scale_pts,
    SkMatrix::Affine_vpts,  SkMatrix::Affine_vpts, SkMatrix::Affine_vpts, SkMatrix::Affine_vpts,
    SkMatrix::Persp_pts,    SkMatrix::Persp_pts,   SkMatrix::Persp_pts,   SkMatrix::Persp_pts,
    SkMatrix::Persp_pts,    SkMatrix::Persp_pts,   SkMatrix::Persp_pts,   SkMatrix::Persp_pts,
};

void SkMatrixPriv::MapHomogeneousPointsWithStride(const SkMatrix& mx, SkPoint3 dst[],
                                                  size_t dstStride, const SkPoint3 src[],
                                                  size_t srcStride, int count) {
    skia_rs_matrix_map_homogeneous_with_stride(rs(&mx), reinterpret_cast<uint8_t*>(dst), dstStride,
            reinterpret_cast<const uint8_t*>(src), srcStride, count);
}
void SkMatrix::mapHomogeneousPoints(SkSpan<SkPoint3> dst, SkSpan<const SkPoint3> src) const {
    SkMatrixPriv::MapHomogeneousPointsWithStride(*this, dst.data(), sizeof(SkPoint3),
            src.data(), sizeof(SkPoint3), min_count(dst, src));
}
void SkMatrix::mapPointsToHomogeneous(SkSpan<SkPoint3> dst, SkSpan<const SkPoint> src) const {
    skia_rs_geometry_map_points_to_homogeneous(rs(this), rs(dst.data()), rs(src.data()),
            std::min(dst.size(), src.size()));
}
void SkMatrix::mapVectors(SkSpan<SkPoint> dst, SkSpan<const SkPoint> src) const {
    skia_rs_geometry_map_vectors(rs(this), rs(dst.data()), rs(src.data()),
            std::min(dst.size(), src.size()));
}
void SkMatrix::mapRectScaleTranslate(SkRect* dst, const SkRect& src) const {
    SkASSERT(dst); SkASSERT(this->isScaleTranslate());
    skia_rs_geometry_map_rect_scale_translate(rs(this), rs(dst), rs(&src));
}
bool SkMatrix::mapRect(SkRect* dst, const SkRect& src) const {
    SkASSERT(dst);
    bool staysRect = false;
    if (skia_rs_geometry_map_rect_non_perspective(rs(this), rs(dst), rs(&src), &staysRect)) {
        return staysRect;
    }
    SkPathBuilder builder;
    builder.addRect(src);
    builder.transform(*this);
    *dst = builder.computeBounds();
    return false;
}
SkScalar SkMatrix::mapRadius(SkScalar radius) const { return skia_rs_matrix_map_radius(rs(this), radius); }
std::optional<SkMatrix> SkMatrix::PolyToPoly(SkSpan<const SkPoint> src, SkSpan<const SkPoint> dst) {
    SkMatrix out;
    return skia_rs_matrix_poly_to_poly(rs(src.data()), src.size(), rs(dst.data()), dst.size(), rs(&out))
            ? std::optional<SkMatrix>(out) : std::nullopt;
}
SkScalar SkMatrix::getMinScale() const { return skia_rs_matrix_get_min_scale(rs(this)); }
SkScalar SkMatrix::getMaxScale() const { return skia_rs_matrix_get_max_scale(rs(this)); }
bool SkMatrix::getMinMaxScales(SkSpan<SkScalar, 2> s) const { return skia_rs_matrix_get_min_max_scales(rs(this), s.data()); }
bool SkMatrix::getMinMaxScales(SkScalar s[2]) const { return skia_rs_matrix_get_min_max_scales(rs(this), s); }

const SkMatrix& SkMatrix::I() { static constexpr SkMatrix identity; return identity; }
const SkMatrix& SkMatrix::InvalidMatrix() {
    static constexpr SkMatrix invalid(SK_ScalarMax, SK_ScalarMax, SK_ScalarMax,
                                      SK_ScalarMax, SK_ScalarMax, SK_ScalarMax,
                                      SK_ScalarMax, SK_ScalarMax, SK_ScalarMax,
                                      kTranslate_Mask | kScale_Mask | kAffine_Mask | kPerspective_Mask);
    return invalid;
}
bool SkMatrix::decomposeScale(SkSize* scale, SkMatrix* rem) const {
    return skia_rs_matrix_decompose_scale(rs(this), rs(scale), rs(rem));
}
size_t SkMatrix::writeToMemory(void* buffer) const {
    constexpr size_t kSize = 9 * sizeof(SkScalar);
    if (buffer) { memcpy(buffer, fMat, kSize); }
    return kSize;
}
size_t SkMatrix::readFromMemory(const void* buffer, size_t length) {
    constexpr size_t kSize = 9 * sizeof(SkScalar);
    if (length < kSize) { return 0; }
    memcpy(fMat, buffer, kSize);
    this->setTypeMask(kUnknown_Mask);
    (void)this->getType();
    return kSize;
}
void SkMatrix::dump() const {
    SkString str;
    str.appendf("[%8.4f %8.4f %8.4f][%8.4f %8.4f %8.4f][%8.4f %8.4f %8.4f]",
                fMat[0], fMat[1], fMat[2], fMat[3], fMat[4], fMat[5], fMat[6], fMat[7], fMat[8]);
    SkDebugf("%s\n", str.c_str());
}
bool SkTreatAsSprite(const SkMatrix& mat, const SkISize& size, const SkSamplingOptions& sampling, bool isAA) {
    return skia_rs_matrix_treat_as_sprite(rs(&mat), rs(size),
            SkSamplingPriv::NoChangeWithIdentityMatrix(sampling),
            sampling.filter == SkFilterMode::kLinear, isAA);
}
bool SkDecomposeUpper2x2(const SkMatrix& m, SkPoint* r1, SkPoint* sc, SkPoint* r2) {
    return skia_rs_matrix_decompose_upper_2x2(rs(&m), rs(r1), rs(sc), rs(r2));
}
SkScalar SkMatrixPriv::DifferentialAreaScale(const SkMatrix& m, const SkPoint& p) {
    return skia_rs_matrix_differential_area_scale(rs(&m), rs(p));
}
bool SkMatrixPriv::NearlyAffine(const SkMatrix& m, const SkRect& bounds, SkScalar tol) {
    return skia_rs_matrix_nearly_affine(rs(&m), rs(&bounds), tol);
}
SkScalar SkMatrixPriv::ComputeResScaleForStroking(const SkMatrix& m) {
    return skia_rs_matrix_compute_res_scale_for_stroking(rs(&m));
}
