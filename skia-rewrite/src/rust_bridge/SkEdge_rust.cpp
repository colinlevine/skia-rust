/*
 * Safe Rust bridge for:
 *   - src/core/SkEdge.cpp
 *   - src/core/SkAnalyticEdge.cpp
 *   - src/core/SkEdgeBuilder.cpp
 *   - src/core/SkAlphaRuns.cpp
 * (Phase 1 Layer 3.2: skia-rs-scan)
 */

#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFixed.h"
#include "src/core/SkAlphaRuns.h"
#include "src/core/SkAnalyticEdge.h"
#include "src/core/SkEdge.h"
#include "src/core/SkEdgeBuilder.h"
#include "src/core/SkMemset.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkPathRaw.h"
#include "src/rust_bridge/gen/skia_rs_geometry.h"
#include "src/rust_bridge/gen/skia_rs_scan.h"

#include <cstddef>
#include <cstdint>
#include <cstring>

static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkRect) == sizeof(Rect));

namespace skia_rs_scan_bridge {
SkiaRsPathRawView to_path_raw_view(const SkPathRaw& raw);
}

namespace {
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
inline const SkiaRsPoint* rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
#define SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
inline const IRect* rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif
inline EdgeBase* rs_edge(SkEdge* e) { return reinterpret_cast<EdgeBase*>(&e->fX); }
inline const EdgeBase* rs_edge(const SkEdge* e) {
    return reinterpret_cast<const EdgeBase*>(&e->fX);
}
inline AnalyticEdgeBase* rs_aedge(SkAnalyticEdge* e) {
    return reinterpret_cast<AnalyticEdgeBase*>(&e->fX);
}
inline const AnalyticEdgeBase* rs_aedge(const SkAnalyticEdge* e) {
    return reinterpret_cast<const AnalyticEdgeBase*>(&e->fX);
}
inline bool is_vertical(const SkEdge* e) {
    return e->fDxDy == 0 && e->fEdgeType == SkEdge::Type::kLine;
}
inline bool is_vertical(const SkAnalyticEdge* e) {
    return e->fDX == 0 && e->fEdgeType == SkAnalyticEdge::Type::kLine;
}
}  // namespace

// Layout guarantees: SkAnalyticEdge* subclasses match Rust #[repr(C)] state structs starting at fX.
#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
static_assert(offsetof(SkAnalyticEdge, fWinding) - offsetof(SkAnalyticEdge, fX) == 31);
static_assert(offsetof(SkAnalyticQuadraticEdge, fQx) - offsetof(SkAnalyticEdge, fX) == 32);
static_assert(offsetof(SkAnalyticQuadraticEdge, fSnappedY) - offsetof(SkAnalyticEdge, fX) == 68);
static_assert(offsetof(SkAnalyticCubicEdge, fCx) - offsetof(SkAnalyticEdge, fX) == 32);
static_assert(offsetof(SkAnalyticCubicEdge, fToFixedShift) - offsetof(SkAnalyticEdge, fX) == 76);
#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic pop
#endif

// ============================================================================
// SkEdge / SkQuadraticEdge / SkCubicEdge (replaces src/core/SkEdge.cpp)
// ============================================================================

#if defined(SK_DEBUG)
void SkEdge::dump() const {
    SkASSERT(fSegmentCount == 0);
    SkDebugf("line edge: firstY:%d lastY:%d x:%g dx/dy:%g\n\twinding:%d curveShift:%u\n",
             fFirstY, fLastY, SkFixedToFloat(fX), SkFixedToFloat(fDxDy),
             static_cast<int8_t>(fWinding), fCurveShift);
}
void SkQuadraticEdge::dump() const {
    SkDebugf("quad edge; %u segment(s) left: firstY:%d lastY:%d x:%g dx/dy:%g\n"
             "\tqx:%g qy:%g dqx:%g dqy:%g ddqx:%g ddqy:%g qLastX:%g qLastY:%g\n"
             "\twinding:%d curveShift:%u\n",
             fSegmentCount, fFirstY, fLastY, SkFixedToFloat(fX), SkFixedToFloat(fDxDy),
             SkFixedToFloat(fQx), SkFixedToFloat(fQy), SkFixedToFloat(fQDxDt),
             SkFixedToFloat(fQDyDt), SkFixedToFloat(fQD2xDt2), SkFixedToFloat(fQD2yDt2),
             SkFixedToFloat(fQLastX), SkFixedToFloat(fQLastY),
             static_cast<int8_t>(fWinding), fCurveShift);
}
void SkCubicEdge::dump() const {
    SkDebugf("cube edge; %u segment(s) left: firstY:%d lastY:%d x:%g dx/dy:%g\n"
             "qx:%g qy:%g dcx:%g dcy:%g ddcx:%g ddcy:%g dddcx:%g dddcy:%g cLastX:%g cLastY:%g\n"
             "\twinding:%d curveShift:%u toFixedShift:%u\n",
             fSegmentCount, fFirstY, fLastY, SkFixedToFloat(fX), SkFixedToFloat(fDxDy),
             SkFixedToFloat(fCx), SkFixedToFloat(fCy), SkFixedToFloat(fCDxDt),
             SkFixedToFloat(fCDyDt), SkFixedToFloat(fCD2xDt2), SkFixedToFloat(fCD2yDt2),
             SkFixedToFloat(fCD3xDt3), SkFixedToFloat(fCD3yDt3), SkFixedToFloat(fCLastX),
             SkFixedToFloat(fCLastY), static_cast<int8_t>(fWinding), fCurveShift, fToFixedShift);
}
#endif

#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
bool SkEdge::setLine(const SkPoint& p0, const SkPoint& p1, const SkIRect* clip) {
    static_assert(offsetof(SkEdge, fCurveShift) - offsetof(SkEdge, fX) == 19);
    return skia_rs_edge_set_line(rs_edge(this), rs(&p0), rs(&p1), rs(clip));
}

bool SkEdge::nextSegment() {
    SkDEBUGFAILF("Shouldn't be asking a linear edge to go to the next curve.");
    return false;
}

bool SkEdge::updateLine(SkFixed xStart, SkFixed yStart, SkFixed xEnd, SkFixed yEnd) {
    return skia_rs_edge_update_line(rs_edge(this), xStart, yStart, xEnd, yEnd);
}

void SkEdge::chopLineWithClip(const SkIRect& clip) {
    skia_rs_edge_chop_line_with_clip(rs_edge(this), rs(&clip));
}

bool SkQuadraticEdge::setQuadratic(const SkPoint pts[3]) {
    static_assert(offsetof(SkQuadraticEdge, fQLastY) - offsetof(SkQuadraticEdge, fQx) == 28);
    if constexpr (offsetof(SkQuadraticEdge, fQx) - offsetof(SkEdge, fX) == 20) {
        return skia_rs_quad_edge_set_quadratic(reinterpret_cast<QuadEdgeState*>(&fX), rs(pts));
    } else {
        alignas(4) uint8_t buf[52];
        std::memcpy(buf, &fX, 20);
        std::memcpy(buf + 20, &fQx, 32);
        bool ok = skia_rs_quad_edge_set_quadratic(reinterpret_cast<QuadEdgeState*>(buf), rs(pts));
        std::memcpy(&fX, buf, 20);
        std::memcpy(&fQx, buf + 20, 32);
        return ok;
    }
}

bool SkQuadraticEdge::nextSegment() {
    if constexpr (offsetof(SkQuadraticEdge, fQx) - offsetof(SkEdge, fX) == 20) {
        return skia_rs_quad_edge_next_segment(reinterpret_cast<QuadEdgeState*>(&fX));
    } else {
        alignas(4) uint8_t buf[52];
        std::memcpy(buf, &fX, 20);
        std::memcpy(buf + 20, &fQx, 32);
        bool ok = skia_rs_quad_edge_next_segment(reinterpret_cast<QuadEdgeState*>(buf));
        std::memcpy(&fX, buf, 20);
        std::memcpy(&fQx, buf + 20, 32);
        return ok;
    }
}

bool SkCubicEdge::setCubic(const SkPoint pts[4]) {
    static_assert(offsetof(SkCubicEdge, fToFixedShift) - offsetof(SkCubicEdge, fCx) == 40);
    if constexpr (offsetof(SkCubicEdge, fCx) - offsetof(SkEdge, fX) == 20) {
        return skia_rs_cubic_edge_set_cubic(reinterpret_cast<CubicEdgeState*>(&fX), rs(pts));
    } else {
        alignas(4) uint8_t buf[64] = {};
        std::memcpy(buf, &fX, 20);
        std::memcpy(buf + 20, &fCx, 41);
        bool ok = skia_rs_cubic_edge_set_cubic(reinterpret_cast<CubicEdgeState*>(buf), rs(pts));
        std::memcpy(&fX, buf, 20);
        std::memcpy(&fCx, buf + 20, 41);
        return ok;
    }
}

bool SkCubicEdge::nextSegment() {
    if constexpr (offsetof(SkCubicEdge, fCx) - offsetof(SkEdge, fX) == 20) {
        return skia_rs_cubic_edge_next_segment(reinterpret_cast<CubicEdgeState*>(&fX));
    } else {
        alignas(4) uint8_t buf[64] = {};
        std::memcpy(buf, &fX, 20);
        std::memcpy(buf + 20, &fCx, 41);
        bool ok = skia_rs_cubic_edge_next_segment(reinterpret_cast<CubicEdgeState*>(buf));
        std::memcpy(&fX, buf, 20);
        std::memcpy(&fCx, buf + 20, 41);
        return ok;
    }
}
#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic pop
#endif

// ============================================================================
// SkAnalyticEdge (replaces src/core/SkAnalyticEdge.cpp)
// ============================================================================

bool SkAnalyticEdge::setLine(const SkPoint& p0, const SkPoint& p1) {
    return skia_rs_analytic_edge_set_line(rs_aedge(this), rs(&p0), rs(&p1));
}

bool SkAnalyticEdge::updateLine(SkFixed x0, SkFixed y0, SkFixed x1, SkFixed y1, SkFixed slope) {
    return skia_rs_analytic_edge_update_line(rs_aedge(this), x0, y0, x1, y1, slope);
}

bool SkAnalyticEdge::update(SkFixed last_y) {
    SkASSERT(last_y >= fLowerY);
    if (fCurveCount < 0) {
        return static_cast<SkAnalyticCubicEdge*>(this)->updateCubic();
    } else if (fCurveCount > 0) {
        return static_cast<SkAnalyticQuadraticEdge*>(this)->updateQuadratic();
    }
    return false;
}

bool SkAnalyticQuadraticEdge::setQuadraticWithoutUpdate(const SkPoint pts[3], int shift) {
    return skia_rs_analytic_quad_set_without_update(
            reinterpret_cast<AnalyticQuadState*>(&fX), rs(pts), shift);
}

bool SkAnalyticQuadraticEdge::setQuadratic(const SkPoint pts[3]) {
    return skia_rs_analytic_quad_set(reinterpret_cast<AnalyticQuadState*>(&fX), rs(pts));
}

bool SkAnalyticQuadraticEdge::updateQuadratic() {
    return skia_rs_analytic_quad_update(reinterpret_cast<AnalyticQuadState*>(&fX));
}

bool SkAnalyticCubicEdge::setCubicWithoutUpdate(const SkPoint pts[4], int shift) {
    return skia_rs_analytic_cubic_set_without_update(
            reinterpret_cast<AnalyticCubicState*>(&fX), rs(pts), shift);
}

bool SkAnalyticCubicEdge::setCubic(const SkPoint pts[4]) {
    return skia_rs_analytic_cubic_set(reinterpret_cast<AnalyticCubicState*>(&fX), rs(pts));
}

bool SkAnalyticCubicEdge::updateCubic() {
    return skia_rs_analytic_cubic_update(reinterpret_cast<AnalyticCubicState*>(&fX));
}

// ============================================================================
// SkEdgeBuilder (replaces src/core/SkEdgeBuilder.cpp)
// ============================================================================

SkEdgeBuilder::Combine SkBasicEdgeBuilder::combineVertical(const SkEdge* edge, SkEdge* last) {
    return static_cast<Combine>(skia_rs_edge_builder_combine_vertical_basic(
            rs_edge(edge), rs_edge(last), fCanCullToTheRight));
}

SkEdgeBuilder::Combine SkAnalyticEdgeBuilder::combineVertical(const SkAnalyticEdge* edge,
                                                              SkAnalyticEdge* last) {
    return static_cast<Combine>(skia_rs_edge_builder_combine_vertical_analytic(
            rs_aedge(edge), rs_aedge(last), fCanCullToTheRight));
}

void SkBasicEdgeBuilder::addLine(const SkPoint pts[]) {
    SkEdge* edge = fAlloc.make<SkEdge>();
    if (edge->setLine(pts[0], pts[1])) {
        Combine c = is_vertical(edge) && !fList.empty()
                            ? this->combineVertical(edge, static_cast<SkEdge*>(fList.back()))
                            : kNo_Combine;
        if (c == kTotal_Combine) { fList.pop_back(); } else if (c == kNo_Combine) { fList.push_back(edge); }
    }
}

void SkAnalyticEdgeBuilder::addLine(const SkPoint pts[]) {
    SkAnalyticEdge* edge = fAlloc.make<SkAnalyticEdge>();
    if (edge->setLine(pts[0], pts[1])) {
        Combine c = is_vertical(edge) && !fList.empty()
                            ? this->combineVertical(edge, static_cast<SkAnalyticEdge*>(fList.back()))
                            : kNo_Combine;
        if (c == kTotal_Combine) { fList.pop_back(); } else if (c == kNo_Combine) { fList.push_back(edge); }
    }
}

void SkBasicEdgeBuilder::addQuad(const SkPoint pts[]) {
    if (auto* edge = fAlloc.make<SkQuadraticEdge>(); edge->setQuadratic(pts)) {
        fList.push_back(edge);
    }
}

void SkAnalyticEdgeBuilder::addQuad(const SkPoint pts[]) {
    if (auto* edge = fAlloc.make<SkAnalyticQuadraticEdge>(); edge->setQuadratic(pts)) {
        fList.push_back(edge);
    }
}

void SkBasicEdgeBuilder::addCubic(const SkPoint pts[]) {
    if (auto* edge = fAlloc.make<SkCubicEdge>(); edge->setCubic(pts)) {
        fList.push_back(edge);
    }
}

void SkAnalyticEdgeBuilder::addCubic(const SkPoint pts[]) {
    if (auto* edge = fAlloc.make<SkAnalyticCubicEdge>(); edge->setCubic(pts)) {
        fList.push_back(edge);
    }
}

SkEdgeBuilder::Combine SkAnalyticEdgeBuilder::addPolyLine(const SkPoint pts[],
                                                          char* arg_edge,
                                                          char** arg_edgePtr) {
    auto* edge = reinterpret_cast<SkAnalyticEdge*>(arg_edge);
    auto** edgePtr = reinterpret_cast<SkAnalyticEdge**>(arg_edgePtr);
    if (edge->setLine(pts[0], pts[1])) {
        return is_vertical(edge) && edgePtr > reinterpret_cast<SkAnalyticEdge**>(fEdgeList)
                       ? this->combineVertical(edge, edgePtr[-1])
                       : kNo_Combine;
    }
    return SkEdgeBuilder::kPartial_Combine;
}

SkRect SkBasicEdgeBuilder::recoverClip(const SkIRect& src) const { return SkRect::Make(src); }
SkRect SkAnalyticEdgeBuilder::recoverClip(const SkIRect& src) const { return SkRect::Make(src); }

char* SkAnalyticEdgeBuilder::allocEdges(size_t n, size_t* size) {
    *size = sizeof(SkAnalyticEdge);
    return reinterpret_cast<char*>(fAlloc.makeArrayDefault<SkAnalyticEdge>(n));
}

int SkEdgeBuilder::buildPoly(const SkPathRaw& raw, const SkIRect* iclip, bool canCullToTheRight) {
    return this->build(raw, iclip, canCullToTheRight);
}

int SkEdgeBuilder::build(const SkPathRaw& raw, const SkIRect* iclip, bool canCullToTheRight) {
    SkiaRsPathRawView view = skia_rs_scan_bridge::to_path_raw_view(raw);
    SkiaRsEdgeSinkVTable sink = {
        this,
        +[](void* ctx, const SkiaRsPoint* pts) {
            static_cast<SkEdgeBuilder*>(ctx)->addLine(reinterpret_cast<const SkPoint*>(pts));
        },
        +[](void* ctx, const SkiaRsPoint* pts) {
            static_cast<SkEdgeBuilder*>(ctx)->addQuad(reinterpret_cast<const SkPoint*>(pts));
        },
        +[](void* ctx, const SkiaRsPoint* pts) {
            static_cast<SkEdgeBuilder*>(ctx)->addCubic(reinterpret_cast<const SkPoint*>(pts));
        },
    };
    bool ok = skia_rs_edge_builder_drive(&view, rs(iclip), canCullToTheRight, &sink);
    fEdgeList = fList.begin();
    return ok ? fList.size() : 0;
}

int SkEdgeBuilder::buildEdges(const SkPathRaw& raw, const SkIRect* shiftedClip) {
    const bool canCullToTheRight = !raw.isKnownToBeConvex();
    fCanCullToTheRight = canCullToTheRight;
    const int count = SkPath::kLine_SegmentMask == raw.segmentMasks()
                              ? this->buildPoly(raw, shiftedClip, canCullToTheRight)
                              : this->build(raw, shiftedClip, canCullToTheRight);
    SkASSERT(count >= 0);
    SkASSERT(canCullToTheRight || count != 1);
    return count;
}

int SkEdgeBuilder::buildEdges(const SkPath& path, const SkIRect* shiftedClip) {
    if (auto raw = SkPathPriv::Raw(path, SkResolveConvexity::kYes)) {
        return this->buildEdges(*raw, shiftedClip);
    }
    return 0;
}

// ============================================================================
// SkAlphaRuns (replaces src/core/SkAlphaRuns.cpp)
// ============================================================================

void SkAlphaRuns::reset(int width) {
    SkASSERT(width > 0);
#ifdef SK_DEBUG
    SkOpts::memset16(reinterpret_cast<uint16_t*>(fRuns), static_cast<uint16_t>(-42), width);
#endif
    skia_rs_alpha_runs_reset(fRuns, fAlpha, width);
    SkDEBUGCODE(fWidth = width;)
    SkDEBUGCODE(this->validate();)
}

#ifdef SK_DEBUG
void SkAlphaRuns::assertValid(int y, int maxStep) const {
    SkASSERT(skia_rs_alpha_runs_assert_valid(fRuns, fAlpha, fWidth, y, maxStep));
}
void SkAlphaRuns::dump() const {
    const int16_t* runs = fRuns;
    const uint8_t* alpha = fAlpha;
    SkDebugf("Runs");
    while (*runs) {
        int n = *runs;
        SkDebugf(" %02x", *alpha);
        if (n > 1) { SkDebugf(",%d", n); }
        alpha += n;
        runs += n;
    }
    SkDebugf("\n");
}
void SkAlphaRuns::validate() const {
    SkASSERT(skia_rs_alpha_runs_validate(fRuns, fWidth));
}
#endif
