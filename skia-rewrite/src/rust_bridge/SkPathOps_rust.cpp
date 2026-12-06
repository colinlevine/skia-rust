/*
 * Safe Rust bridge for Phase 1 Layer 3.1 skia-rs-pathops:
 *   Public API (Op, Simplify, AsWinding, ComputeTightBounds, SkOpBuilder),
 *   SkPathOpsTypes, SkPathOpsLine/Quad/Conic/Cubic/Curve/Rect/CubicHull/CubicToQuads,
 *   SkReduceOrder, and SkIntersections / SkPathOpsTSect.
 */

#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkTypes.h"
#include "include/pathops/SkPathOps.h"
#include "src/core/SkGeometry.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkPathRaw.h"
#include "src/pathops/SkIntersections.h"
#include "src/pathops/SkPathOpsBounds.h"
#include "src/pathops/SkPathOpsCommon.h"
#include "src/pathops/SkPathOpsConic.h"
#include "src/pathops/SkPathOpsCubic.h"
#include "src/pathops/SkPathOpsCurve.h"
#include "src/pathops/SkPathOpsLine.h"
#include "src/pathops/SkPathOpsPoint.h"
#include "src/pathops/SkPathOpsQuad.h"
#include "src/pathops/SkPathOpsRect.h"
#include "src/pathops/SkPathOpsTypes.h"
#include "src/pathops/SkReduceOrder.h"
#include "src/rust_bridge/gen/skia_rs_pathops.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <vector>

static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkRect) == 16);
static_assert(sizeof(SkDPoint) == sizeof(DPoint));
static_assert(sizeof(SkDVector) == sizeof(DVector));
static_assert(sizeof(SkDRect) == 32);
static_assert(sizeof(SkPathOpsBounds) == 16);

namespace {

inline const SkiaRsPoint* as_pt(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
inline SkiaRsPoint* as_pt(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
inline const DPoint* as_dp(const SkDPoint* p) { return reinterpret_cast<const DPoint*>(p); }
inline DPoint* as_dp(SkDPoint* p) { return reinterpret_cast<DPoint*>(p); }
inline DPoint to_dp(const SkDPoint& p) { return std::bit_cast<DPoint>(p); }
inline SkDPoint from_dp(DPoint p) { return std::bit_cast<SkDPoint>(p); }
inline SkDVector from_dv(DVector v) { return std::bit_cast<SkDVector>(v); }
inline DRect* as_dr(SkDRect* r) { return reinterpret_cast<DRect*>(r); }
inline PathOpsBounds* as_pb(SkPathOpsBounds* b) { return reinterpret_cast<PathOpsBounds*>(b); }
inline Rect* as_rect(SkRect* r) { return reinterpret_cast<Rect*>(r); }

SkPath path_from_rust_buf(SkiaRsPathOpsBuf* buf) {
    size_t npts = 0, nvbs = 0, ncns = 0;
    const auto* pts = reinterpret_cast<const SkPoint*>(skia_rs_pathops_buf_points(buf, &npts));
    const uint8_t* vbs = skia_rs_pathops_buf_verbs(buf, &nvbs);
    const float* cns = skia_rs_pathops_buf_conics(buf, &ncns);
    auto ft = static_cast<SkPathFillType>(skia_rs_pathops_buf_fill_type(buf));
    SkPathBuilder pb(ft);
    if (nvbs > 0) {
        pb.addRaw(SkPathRaw{{pts, npts},
                            {reinterpret_cast<const SkPathVerb*>(vbs), nvbs},
                            {cns, ncns},
                            SkRect::MakeEmpty(),
                            ft,
                            SkPathConvexity::kUnknown,
                            0},
                  SkPathBuilder::Reserve::kExact);
    }
    skia_rs_pathops_buf_free(buf);
    return pb.detach();
}

FfiPathInput extract_input(const SkPath& path, uint8_t op = 0) {
    auto pts = path.points();
    auto vbs = path.verbs();
    auto cns = path.conicWeights();
    return FfiPathInput{as_pt(pts.data()),
                        pts.size(),
                        reinterpret_cast<const uint8_t*>(vbs.data()),
                        vbs.size(),
                        cns.data(),
                        cns.size(),
                        static_cast<uint8_t>(path.getFillType()),
                        static_cast<uint8_t>(SkPathPriv::GetConvexityOrUnknown(path)),
                        op};
}

}  // namespace

// ============================================================================
// Public PathOps API: Op, Simplify, AsWinding, ComputeTightBounds, SkOpBuilder
// ============================================================================

std::optional<SkPath> OpDebug(const SkPath& one, const SkPath& two, SkPathOp op
        SkDEBUGPARAMS(bool) SkDEBUGPARAMS(const char*)) {
    if (!one.isFinite() || !two.isFinite()) {
        return {};
    }
    auto d1 = extract_input(one), d2 = extract_input(two);
    SkiaRsPathOpsBuf* buf = skia_rs_pathops_op(
            d1.pts, d1.pt_count, d1.vbs, d1.vb_count, d1.cns, d1.cn_count, d1.fill_type, d1.convexity,
            d2.pts, d2.pt_count, d2.vbs, d2.vb_count, d2.cns, d2.cn_count, d2.fill_type, d2.convexity,
            static_cast<uint8_t>(op));
    return buf ? std::optional<SkPath>(path_from_rust_buf(buf)) : std::nullopt;
}

std::optional<SkPath> Op(const SkPath& one, const SkPath& two, SkPathOp op) {
    return OpDebug(one, two, op SkDEBUGPARAMS(true) SkDEBUGPARAMS(nullptr));
}

std::optional<SkPath> SimplifyDebug(const SkPath& path
        SkDEBUGPARAMS(bool) SkDEBUGPARAMS(const char*)) {
    if (!path.isFinite()) {
        return {};
    }
    auto d = extract_input(path);
    SkiaRsPathOpsBuf* buf = skia_rs_pathops_simplify(
            d.pts, d.pt_count, d.vbs, d.vb_count, d.cns, d.cn_count, d.fill_type, d.convexity);
    return buf ? std::optional<SkPath>(path_from_rust_buf(buf)) : std::nullopt;
}

std::optional<SkPath> Simplify(const SkPath& path) {
    return SimplifyDebug(path SkDEBUGPARAMS(true) SkDEBUGPARAMS(nullptr));
}

std::optional<SkPath> AsWinding(const SkPath& path) {
    if (!path.isFinite()) {
        return {};
    }
    auto d = extract_input(path);
    SkiaRsPathOpsBuf* buf = skia_rs_pathops_as_winding(
            d.pts, d.pt_count, d.vbs, d.vb_count, d.cns, d.cn_count, d.fill_type, d.convexity);
    return buf ? std::optional<SkPath>(path_from_rust_buf(buf)) : std::nullopt;
}

bool ComputeTightBounds(const SkPath& path, SkRect* result) {
    auto d = extract_input(path);
    return skia_rs_pathops_tight_bounds(
            d.pts, d.pt_count, d.vbs, d.vb_count, d.cns, d.cn_count, d.fill_type, as_rect(result));
}

void SkOpBuilder::ReversePath(SkPath* path) {
    auto lastPt = path->getLastPt();
    if (!lastPt.has_value()) {
        return;
    }
    SkPathBuilder temp;
    temp.moveTo(*lastPt);
    SkPathPriv::ReversePathTo(&temp, *path);
    temp.close();
    *path = temp.detach();
}

bool SkOpBuilder::FixWinding(SkPath* path) {
    auto d = extract_input(*path);
    SkiaRsPathOpsBuf* buf = nullptr;
    if (!skia_rs_pathops_fix_winding(d.pts, d.pt_count, d.vbs, d.vb_count, d.cns, d.cn_count,
                                     d.fill_type, d.convexity, &buf)) {
        return false;
    }
    if (buf) {
        *path = path_from_rust_buf(buf);
    }
    return true;
}

void SkOpBuilder::add(const SkPath& path, SkPathOp op) {
    if (fOps.empty() && op != kUnion_SkPathOp) {
        fPathRefs.push_back() = SkPath();
        *fOps.append() = kUnion_SkPathOp;
    }
    fPathRefs.push_back() = path;
    *fOps.append() = op;
}

void SkOpBuilder::reset() {
    fPathRefs.clear();
    fOps.reset();
}

std::optional<SkPath> SkOpBuilder::resolve() {
    const int count = fOps.size();
    std::vector<FfiPathInput> inputs;
    inputs.reserve(static_cast<size_t>(count));
    for (int i = 0; i < count; ++i) {
        inputs.push_back(extract_input(fPathRefs[i], static_cast<uint8_t>(fOps[i])));
    }
    SkiaRsPathOpsBuf* buf = skia_rs_pathops_builder_resolve(inputs.data(), inputs.size());
    reset();
    return buf ? std::optional<SkPath>(path_from_rust_buf(buf)) : std::nullopt;
}

// ============================================================================
// SkPathOpsTypes.cpp symbols
// ============================================================================

bool AlmostBequalUlps(float a, float b) { return skia_rs_pathops_almost_bequal_ulps(a, b); }
bool AlmostPequalUlps(float a, float b) { return skia_rs_pathops_almost_pequal_ulps(a, b); }
bool AlmostDequalUlps(float a, float b) { return skia_rs_pathops_almost_dequal_ulps_f32(a, b); }
bool AlmostDequalUlps(double a, double b) { return skia_rs_pathops_almost_dequal_ulps_f64(a, b); }
bool AlmostEqualUlps(float a, float b) { return skia_rs_pathops_almost_equal_ulps(a, b); }
bool AlmostEqualUlpsNoNormalCheck(float a, float b) { return skia_rs_pathops_almost_equal_ulps_no_normal_check(a, b); }
bool AlmostEqualUlps_Pin(float a, float b) { return skia_rs_pathops_almost_equal_ulps_pin(a, b); }
bool NotAlmostEqualUlps(float a, float b) { return skia_rs_pathops_not_almost_equal_ulps(a, b); }
bool NotAlmostEqualUlps_Pin(float a, float b) { return skia_rs_pathops_not_almost_equal_ulps_pin(a, b); }
bool NotAlmostDequalUlps(float a, float b) { return skia_rs_pathops_not_almost_dequal_ulps(a, b); }
bool RoughlyEqualUlps(float a, float b) { return skia_rs_pathops_roughly_equal_ulps(a, b); }
bool AlmostBetweenUlps(float a, float b, float c) { return skia_rs_pathops_almost_between_ulps(a, b, c); }
bool AlmostLessUlps(float a, float b) { return skia_rs_pathops_almost_less_ulps(a, b); }
bool AlmostLessOrEqualUlps(float a, float b) { return skia_rs_pathops_almost_less_or_equal_ulps(a, b); }
int UlpsDistance(float a, float b) { return skia_rs_pathops_ulps_distance(a, b); }

SkOpGlobalState::SkOpGlobalState(SkOpContourHead* head,
                                 SkArenaAlloc* allocator
                                 SkDEBUGPARAMS(bool debugSkipAssert)
                                 SkDEBUGPARAMS(const char* testName))
    : fAllocator(allocator), fCoincidence(nullptr), fContourHead(head)
    , fNested(0), fWindingFailed(false), fPhase(SkOpPhase::kIntersecting)
    SkDEBUGPARAMS(fDebugTestName(testName)) SkDEBUGPARAMS(fAngleID(0))
    SkDEBUGPARAMS(fCoinID(0)) SkDEBUGPARAMS(fContourID(0))
    SkDEBUGPARAMS(fPtTID(0)) SkDEBUGPARAMS(fSegmentID(0))
    SkDEBUGPARAMS(fSpanID(0)) SkDEBUGPARAMS(fDebugSkipAssert(debugSkipAssert)) {}

// ============================================================================
// SkDLine / SkDQuad / SkDConic / SkDCubic / SkDRect / SkDCurve / SkReduceOrder
// ============================================================================

SkDPoint SkDLine::ptAtT(double t) const { return from_dp(skia_rs_pathops_dline_pt_at_t(as_dp(fPts), t)); }
double SkDLine::exactPoint(const SkDPoint& xy) const { return skia_rs_pathops_dline_exact_point(as_dp(fPts), to_dp(xy)); }
double SkDLine::nearPoint(const SkDPoint& xy, bool* unequal) const { return skia_rs_pathops_dline_near_point(as_dp(fPts), to_dp(xy), unequal); }
bool SkDLine::nearRay(const SkDPoint& xy) const { return skia_rs_pathops_dline_near_ray(as_dp(fPts), to_dp(xy)); }

int SkDQuad::AddValidTs(double s[], int realRoots, double* t) { return skia_rs_pathops_dquad_add_valid_ts(s, realRoots, t); }
int SkDQuad::RootsReal(double A, double B, double C, double t[2]) { return skia_rs_pathops_dquad_roots_real(A, B, C, t); }
int SkDQuad::RootsValidT(const double A, const double B, const double C, double s[2]) { return skia_rs_pathops_dquad_roots_valid_t(A, B, C, s); }
int SkDQuad::FindExtrema(const double src[], double tValue[1]) { return skia_rs_pathops_dquad_find_extrema(src[0], src[2], src[4], tValue); }
SkDPoint SkDQuad::ptAtT(double t) const { return from_dp(skia_rs_pathops_dquad_pt_at_t(as_dp(fPts), t)); }
SkDVector SkDQuad::dxdyAtT(double t) const { return from_dv(skia_rs_pathops_dquad_dxdy_at_t(as_dp(fPts), t)); }
SkDQuad SkDQuad::subDivide(double t1, double t2) const {
    SkDQuad res;
    skia_rs_pathops_dquad_sub_divide(as_dp(fPts), t1, t2, as_dp(res.fPts));
    return res;
}

SkDPoint SkDConic::ptAtT(double t) const { return from_dp(skia_rs_pathops_dconic_pt_at_t(as_dp(fPts.fPts), fWeight, t)); }
SkDVector SkDConic::dxdyAtT(double t) const { return from_dv(skia_rs_pathops_dconic_dxdy_at_t(as_dp(fPts.fPts), fWeight, t)); }
SkDConic SkDConic::subDivide(double t1, double t2) const {
    SkDConic res;
    skia_rs_pathops_dconic_sub_divide(as_dp(fPts.fPts), fWeight, t1, t2, as_dp(res.fPts.fPts), &res.fWeight);
    return res;
}

const int SkDCubic::gPrecisionUnit = 1 << 20;
void SkDCubic::Coefficients(const double* src, double* A, double* B, double* C, double* D) { skia_rs_pathops_dcubic_coefficients(src[0], src[2], src[4], src[6], A, B, C, D); }
int SkDCubic::FindExtrema(const double src[], double tValue[2]) { return skia_rs_pathops_dcubic_find_extrema(src[0], src[2], src[4], src[6], tValue); }
int SkDCubic::RootsValidT(const double A, const double B, const double C, double D, double s[3]) { return skia_rs_pathops_dcubic_roots_valid_t(A, B, C, D, s); }
int SkDCubic::RootsReal(double A, double B, double C, double D, double t[3]) { return skia_rs_pathops_dcubic_roots_real(A, B, C, D, t); }
int SkDCubic::ComplexBreak(const SkPoint points[4], SkScalar* t) { return skia_rs_pathops_dcubic_complex_break(as_pt(points), t); }
int SkDCubic::convexHull(char order[4]) const {
    int8_t tmp[4] = {};
    int n = skia_rs_pathops_dcubic_convex_hull(as_dp(fPts), tmp);
    for (int i = 0; i < 4; ++i) order[i] = static_cast<char>(tmp[i]);
    return n;
}
int SkDCubic::searchRoots(double extremes[6], int extrema, double axisIntercept,
                          SearchAxis xAxis, double* validRoots) const {
    return skia_rs_pathops_dcubic_search_roots(as_dp(fPts), extremes, extrema, axisIntercept,
                                               static_cast<int>(xAxis), validRoots);
}
double SkDCubic::calcPrecision() const { return skia_rs_pathops_dcubic_calc_precision(as_dp(fPts)); }
int SkDCubic::findInflections(double tValues[2]) const { return skia_rs_pathops_dcubic_find_inflections(as_dp(fPts), tValues); }
int SkDCubic::findMaxCurvature(double tValues[]) const { return skia_rs_pathops_dcubic_find_max_curvature(as_dp(fPts), tValues); }
bool SkDCubic::endsAreExtremaInXOrY() const { return skia_rs_pathops_dcubic_ends_are_extrema(as_dp(fPts)); }
SkDPoint SkDCubic::ptAtT(double t) const { return from_dp(skia_rs_pathops_dcubic_pt_at_t(as_dp(fPts), t)); }
SkDVector SkDCubic::dxdyAtT(double t) const { return from_dv(skia_rs_pathops_dcubic_dxdy_at_t(as_dp(fPts), t)); }
SkDCubicPair SkDCubic::chopAt(double t) const {
    SkDCubicPair pair;
    skia_rs_pathops_dcubic_chop_at(as_dp(fPts), t, as_dp(pair.pts.data()));
    return pair;
}
SkDQuad SkDCubic::toQuad() const {
    SkDQuad q;
    skia_rs_pathops_dcubic_to_quad(as_dp(fPts), as_dp(q.fPts));
    return q;
}
SkDCubic SkDCubic::subDivide(double t1, double t2) const {
    SkDCubic res;
    skia_rs_pathops_dcubic_sub_divide(as_dp(fPts), t1, t2, as_dp(res.fPts));
    return res;
}

void SkDRect::setBounds(const SkDQuad& curve, const SkDQuad& sub, double tStart, double tEnd) {
    skia_rs_pathops_drect_set_quad_bounds(as_dp(curve.fPts), as_dp(sub.fPts), tStart, tEnd, as_dr(this));
}
void SkDRect::setBounds(const SkDConic& curve, const SkDConic& sub, double tStart, double tEnd) {
    skia_rs_pathops_drect_set_conic_bounds(as_dp(curve.fPts.fPts), curve.fWeight,
                                           as_dp(sub.fPts.fPts), sub.fWeight, tStart, tEnd, as_dr(this));
}
void SkDRect::setBounds(const SkDCubic& curve, const SkDCubic& sub, double tStart, double tEnd) {
    skia_rs_pathops_drect_set_cubic_bounds(as_dp(curve.fPts), as_dp(sub.fPts), tStart, tEnd, as_dr(this));
}

void SkDCurve::setQuadBounds(const SkPoint curve[3], SkScalar, double tStart, double tEnd, SkPathOpsBounds* bounds) {
    skia_rs_pathops_dcurve_set_quad_bounds(as_dp(fQuad.fPts), as_pt(curve), tStart, tEnd, as_pb(bounds));
}
void SkDCurve::setConicBounds(const SkPoint curve[3], SkScalar curveWeight, double tStart, double tEnd, SkPathOpsBounds* bounds) {
    skia_rs_pathops_dcurve_set_conic_bounds(as_dp(fConic.fPts.fPts), fConic.fWeight, as_pt(curve), curveWeight,
                                            tStart, tEnd, as_pb(bounds));
}
void SkDCurve::setCubicBounds(const SkPoint curve[4], SkScalar, double tStart, double tEnd, SkPathOpsBounds* bounds) {
    skia_rs_pathops_dcurve_set_cubic_bounds(as_dp(fCubic.fPts), as_pt(curve), tStart, tEnd, as_pb(bounds));
}

int SkReduceOrder::reduce(const SkDLine& line) { return skia_rs_pathops_reduce_line(as_dp(line.fPts), as_dp(fCubic.fPts)); }
int SkReduceOrder::reduce(const SkDQuad& quad) { return skia_rs_pathops_reduce_quad(as_dp(quad.fPts), as_dp(fCubic.fPts)); }
int SkReduceOrder::reduce(const SkDCubic& cubic, Quadratics allowQuadratics) {
    return skia_rs_pathops_reduce_cubic(as_dp(cubic.fPts), static_cast<int>(allowQuadratics), as_dp(fCubic.fPts));
}
SkPath::Verb SkReduceOrder::Conic(const SkConic& conic, SkPoint* reducePts) {
    return static_cast<SkPath::Verb>(skia_rs_pathops_reduce_conic_pts(as_pt(conic.fPts), conic.fW, as_pt(reducePts)));
}
SkPath::Verb SkReduceOrder::Quad(const SkPoint pts[3], SkPoint* reducePts) {
    return static_cast<SkPath::Verb>(skia_rs_pathops_reduce_quad_pts(as_pt(pts), as_pt(reducePts)));
}
SkPath::Verb SkReduceOrder::Cubic(const SkPoint pts[4], SkPoint* reducePts) {
    return static_cast<SkPath::Verb>(skia_rs_pathops_reduce_cubic_pts(as_pt(pts), as_pt(reducePts)));
}

// ============================================================================
// SkIntersections methods
// ============================================================================

namespace {

FfiIntersections to_ffi(const SkDPoint pt[13], const SkDPoint pt2[2], const double t[2][13],
                        const uint16_t isCoin[2], const bool nearlySame[2],
                        unsigned char used, unsigned char max, bool allowNear, bool swap) {
    FfiIntersections f;
    memcpy(f.pt, pt, sizeof(f.pt));
    memcpy(f.pt2, pt2, sizeof(f.pt2));
    memcpy(f.t, t, sizeof(f.t));
    f.is_coincident[0] = isCoin[0]; f.is_coincident[1] = isCoin[1];
    f.nearly_same[0] = nearlySame[0]; f.nearly_same[1] = nearlySame[1];
    f.used = used; f.max = max; f.allow_near = allowNear; f.swap = swap;
    return f;
}

void from_ffi(const FfiIntersections& f, SkDPoint pt[13], SkDPoint pt2[2], double t[2][13],
              uint16_t isCoin[2], bool nearlySame[2],
              unsigned char& used, unsigned char& max, bool& allowNear, bool& swap) {
    memcpy(pt, f.pt, sizeof(f.pt));
    memcpy(pt2, f.pt2, sizeof(f.pt2));
    memcpy(t, f.t, sizeof(f.t));
    isCoin[0] = f.is_coincident[0]; isCoin[1] = f.is_coincident[1];
    nearlySame[0] = f.nearly_same[0]; nearlySame[1] = f.nearly_same[1];
    used = f.used; max = f.max; allowNear = f.allow_near; swap = f.swap;
}

}  // namespace

#define I_CALL(fn, ...)                                                                        \
    do {                                                                                       \
        FfiIntersections f = to_ffi(fPt, fPt2, fT, fIsCoincident, fNearlySame, fUsed, fMax,    \
                                    fAllowNear, fSwap);                                        \
        int n = fn(&f, __VA_ARGS__);                                                           \
        from_ffi(f, fPt, fPt2, fT, fIsCoincident, fNearlySame, fUsed, fMax, fAllowNear, fSwap);\
        return n;                                                                              \
    } while (0)

int SkIntersections::horizontal(const SkDLine& line, double left, double right, double y, bool flipped) { I_CALL(skia_rs_pathops_i_horizontal_line, as_dp(line.fPts), left, right, y, flipped); }
int SkIntersections::vertical(const SkDLine& line, double top, double bottom, double x, bool flipped) { I_CALL(skia_rs_pathops_i_vertical_line, as_dp(line.fPts), top, bottom, x, flipped); }
int SkIntersections::horizontal(const SkDQuad& quad, double left, double right, double y, bool flipped) { I_CALL(skia_rs_pathops_i_horizontal_quad, as_dp(quad.fPts), left, right, y, flipped); }
int SkIntersections::vertical(const SkDQuad& quad, double top, double bottom, double x, bool flipped) { I_CALL(skia_rs_pathops_i_vertical_quad, as_dp(quad.fPts), top, bottom, x, flipped); }
int SkIntersections::horizontal(const SkDConic& conic, double left, double right, double y, bool flipped) { I_CALL(skia_rs_pathops_i_horizontal_conic, as_dp(conic.fPts.fPts), conic.fWeight, left, right, y, flipped); }
int SkIntersections::vertical(const SkDConic& conic, double top, double bottom, double x, bool flipped) { I_CALL(skia_rs_pathops_i_vertical_conic, as_dp(conic.fPts.fPts), conic.fWeight, top, bottom, x, flipped); }
int SkIntersections::horizontal(const SkDCubic& cubic, double left, double right, double y, bool flipped) { I_CALL(skia_rs_pathops_i_horizontal_cubic, as_dp(cubic.fPts), left, right, y, flipped); }
int SkIntersections::vertical(const SkDCubic& cubic, double top, double bottom, double x, bool flipped) { I_CALL(skia_rs_pathops_i_vertical_cubic, as_dp(cubic.fPts), top, bottom, x, flipped); }

int SkIntersections::intersect(const SkDLine& a, const SkDLine& b) { I_CALL(skia_rs_pathops_i_line_line, as_dp(a.fPts), as_dp(b.fPts)); }
int SkIntersections::intersect(const SkDQuad& q, const SkDLine& l) { I_CALL(skia_rs_pathops_i_quad_line, as_dp(q.fPts), as_dp(l.fPts)); }
int SkIntersections::intersect(const SkDConic& c, const SkDLine& l) { I_CALL(skia_rs_pathops_i_conic_line, as_dp(c.fPts.fPts), c.fWeight, as_dp(l.fPts)); }
int SkIntersections::intersect(const SkDCubic& c, const SkDLine& l) { I_CALL(skia_rs_pathops_i_cubic_line, as_dp(c.fPts), as_dp(l.fPts)); }
int SkIntersections::intersect(const SkDQuad& q1, const SkDQuad& q2) { I_CALL(skia_rs_pathops_i_quad_quad, as_dp(q1.fPts), as_dp(q2.fPts)); }
int SkIntersections::intersect(const SkDConic& c, const SkDQuad& q) { I_CALL(skia_rs_pathops_i_conic_quad, as_dp(c.fPts.fPts), c.fWeight, as_dp(q.fPts)); }
int SkIntersections::intersect(const SkDConic& c1, const SkDConic& c2) { I_CALL(skia_rs_pathops_i_conic_conic, as_dp(c1.fPts.fPts), c1.fWeight, as_dp(c2.fPts.fPts), c2.fWeight); }
int SkIntersections::intersect(const SkDCubic& c, const SkDQuad& q) { I_CALL(skia_rs_pathops_i_cubic_quad, as_dp(c.fPts), as_dp(q.fPts)); }
int SkIntersections::intersect(const SkDCubic& cu, const SkDConic& co) { I_CALL(skia_rs_pathops_i_cubic_conic, as_dp(cu.fPts), as_dp(co.fPts.fPts), co.fWeight); }
int SkIntersections::intersect(const SkDCubic& c1, const SkDCubic& c2) { I_CALL(skia_rs_pathops_i_cubic_cubic, as_dp(c1.fPts), as_dp(c2.fPts)); }

int SkIntersections::intersectRay(const SkDLine& a, const SkDLine& b) { I_CALL(skia_rs_pathops_i_ray_line, as_dp(a.fPts), as_dp(b.fPts)); }
int SkIntersections::intersectRay(const SkDQuad& q, const SkDLine& l) { I_CALL(skia_rs_pathops_i_ray_quad, as_dp(q.fPts), as_dp(l.fPts)); }
int SkIntersections::intersectRay(const SkDConic& c, const SkDLine& l) { I_CALL(skia_rs_pathops_i_ray_conic, as_dp(c.fPts.fPts), c.fWeight, as_dp(l.fPts)); }
int SkIntersections::intersectRay(const SkDCubic& c, const SkDLine& l) { I_CALL(skia_rs_pathops_i_ray_cubic, as_dp(c.fPts), as_dp(l.fPts)); }

int SkIntersections::insert(double one, double two, const SkDPoint& pt) { I_CALL(skia_rs_pathops_i_insert, one, two, to_dp(pt)); }
int SkIntersections::insertCoincident(double one, double two, const SkDPoint& pt) { I_CALL(skia_rs_pathops_i_insert_coincident, one, two, to_dp(pt)); }
int SkIntersections::debugCoincidentUsed() const {
    FfiIntersections f = to_ffi(fPt, fPt2, fT, fIsCoincident, fNearlySame, fUsed, fMax, fAllowNear, fSwap);
    return skia_rs_pathops_i_debug_coincident_used(&f);
}

#undef I_CALL
