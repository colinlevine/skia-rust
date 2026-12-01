/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/geometry/GrAAConvexTessellator.cpp
 *   - src/gpu/ganesh/geometry/GrTriangulator.cpp
 *   - src/gpu/ganesh/geometry/GrAATriangulator.cpp
 *
 * Delegates all convex AA tessellation and general/AA sweep-line polygon
 * triangulation (Stages 1-6 + AA boundary extraction, simplification,
 * overlap collapsing, and extrusion) to safe Rust (`skia-rs-ganesh-geom`).
 */

#include "src/gpu/ganesh/geometry/GrAAConvexTessellator.h"
#include "src/gpu/ganesh/geometry/GrAATriangulator.h"
#include "src/gpu/ganesh/geometry/GrTriangulator.h"

#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkTo.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/ganesh/GrEagerVertexAllocator.h"

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <limits>
#include <tuple>
#include <utility>

namespace {

struct FfiAAConvexResult;
struct FfiTriangulateResult;

struct FfiTriangulateConfig {
    uint8_t fill_type;
    bool round_vertices_to_quarter_pixel;
    bool emit_coverage;
    bool preserve_collinear_vertices;
    bool collect_breadcrumb_triangles;
    bool is_aa;
    SkRect path_bounds;
    float tolerance;
    SkRect clip_bounds;
};

} // namespace

extern "C" {

// GrAAConvexTessellator
FfiAAConvexResult* skia_rs_ganesh_aa_convex_tessellate(
        int32_t style, float stroke_width, int32_t join, float miter_limit,
        const float* m9, const SkRect* bounds,
        const uint8_t* verbs, size_t verb_cnt,
        const SkPoint* pts, size_t pt_cnt,
        const float* weights, size_t weight_cnt);
bool skia_rs_ganesh_aa_convex_ok(const FfiAAConvexResult* r);
int32_t skia_rs_ganesh_aa_convex_side(const FfiAAConvexResult* r);
const SkPoint* skia_rs_ganesh_aa_convex_pts(const FfiAAConvexResult* r, size_t* out_len);
const float* skia_rs_ganesh_aa_convex_coverages(const FfiAAConvexResult* r, size_t* out_len);
const int32_t* skia_rs_ganesh_aa_convex_indices(const FfiAAConvexResult* r, size_t* out_len);
void skia_rs_ganesh_aa_convex_free(FfiAAConvexResult* r);

// GrTriangulator & GrAATriangulator
FfiTriangulateResult* skia_rs_ganesh_triangulate_path(
        const uint8_t* verbs, size_t verb_cnt,
        const SkPoint* points, size_t point_cnt,
        const float* conics, size_t conic_cnt,
        const FfiTriangulateConfig* cfg);
bool skia_rs_ganesh_tri_success(const FfiTriangulateResult* r);
bool skia_rs_ganesh_tri_is_linear(const FfiTriangulateResult* r);
bool skia_rs_ganesh_tri_has_polys(const FfiTriangulateResult* r);
int64_t skia_rs_ganesh_tri_count_points(const FfiTriangulateResult* r);
const float* skia_rs_ganesh_tri_vertex_floats(const FfiTriangulateResult* r, size_t* out_len);
const SkPoint* skia_rs_ganesh_tri_stage4_breadcrumbs(const FfiTriangulateResult* r,
                                                     size_t* out_tri_cnt);
const SkPoint* skia_rs_ganesh_tri_stage6_breadcrumbs(const FfiTriangulateResult* r,
                                                     size_t* out_tri_cnt);
void skia_rs_ganesh_tri_free(FfiTriangulateResult* r);

bool skia_rs_ganesh_tri_sweep_lt(bool horizontal, SkPoint a, SkPoint b);
bool skia_rs_ganesh_tri_line_intersect(double a1, double b1, double c1,
                                       double a2, double b2, double c2,
                                       SkPoint* out_pt);
bool skia_rs_ganesh_tri_edge_intersect(double a1, double b1, double c1,
                                       SkPoint top1, SkPoint bot1, uint8_t type1,
                                       uint8_t top1_alpha, uint8_t bot1_alpha,
                                       double a2, double b2, double c2,
                                       SkPoint top2, SkPoint bot2, uint8_t type2,
                                       uint8_t top2_alpha, uint8_t bot2_alpha,
                                       SkPoint* out_pt, uint8_t* out_alpha);

} // extern "C"

// ============================================================================
// 1. GrAAConvexTessellator
// ============================================================================

void GrAAConvexTessellator::rewind() {
    fPts.clear();
    fCoverages.clear();
    fIndices.clear();
    fNorms.clear();
    fBisectors.clear();
    fMovable.clear();
    fInitialRing.rewind();
    fCandidateVerts.rewind();
    fSide = SkPointPriv::kOn_Side;
}

bool GrAAConvexTessellator::tessellate(const SkMatrix& m, const SkPath& path) {
    this->rewind();

    float m9[9];
    m.get9(m9);
    SkRect bounds = path.getBounds();

    SkSpan<const SkPathVerb> verbs = path.verbs();
    SkSpan<const SkPoint> pts = path.points();
    SkSpan<const float> weights = path.conicWeights();

    FfiAAConvexResult* res = skia_rs_ganesh_aa_convex_tessellate(
            static_cast<int32_t>(fStyle),
            fStrokeWidth,
            static_cast<int32_t>(fJoin),
            fMiterLimit,
            m9,
            &bounds,
            reinterpret_cast<const uint8_t*>(verbs.data()),
            verbs.size(),
            pts.data(),
            pts.size(),
            weights.data(),
            weights.size());

    bool ok = skia_rs_ganesh_aa_convex_ok(res);
    fSide = static_cast<SkPointPriv::Side>(skia_rs_ganesh_aa_convex_side(res));

    size_t nPts = 0;
    const SkPoint* outPts = skia_rs_ganesh_aa_convex_pts(res, &nPts);
    if (outPts && nPts > 0) {
        fPts.append(static_cast<int>(nPts), outPts);
    }

    size_t nCov = 0;
    const float* outCov = skia_rs_ganesh_aa_convex_coverages(res, &nCov);
    if (outCov && nCov > 0) {
        fCoverages.append(static_cast<int>(nCov), outCov);
    }

    size_t nIdx = 0;
    const int32_t* outIdx = skia_rs_ganesh_aa_convex_indices(res, &nIdx);
    if (outIdx && nIdx > 0) {
        fIndices.append(static_cast<int>(nIdx), outIdx);
    }

    skia_rs_ganesh_aa_convex_free(res);
    return ok;
}

// ============================================================================
// 2. GrTriangulator & GrAATriangulator
// ============================================================================

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)

namespace {

// Arena-owned Poly carrier holding the Rust-computed triangulation result so its
// lifetime is tied strictly to SkArenaAlloc with zero heap leaks.
struct ArenaPolyCarrier : public GrTriangulator::Poly {
    ArenaPolyCarrier(int64_t countPts,
                     float* floats,
                     size_t floatCnt,
                     SkPoint* s6Breadcrumbs,
                     size_t s6TriCnt,
                     bool aa)
            : Poly(nullptr, 1)
            , countPoints(countPts)
            , vertexFloats(floats)
            , vertexFloatCount(floatCnt)
            , stage6Breadcrumbs(s6Breadcrumbs)
            , stage6TriCount(s6TriCnt)
            , isAA(aa) {}

    int64_t countPoints;
    float* vertexFloats;
    size_t vertexFloatCount;
    SkPoint* stage6Breadcrumbs;
    size_t stage6TriCount;
    bool isAA;
};

template <class T, T* T::*Prev, T* T::*Next>
void list_insert(T* t, T* prev, T* next, T** head, T** tail) {
    t->*Prev = prev;
    t->*Next = next;
    if (prev) {
        prev->*Next = t;
    } else if (head) {
        *head = t;
    }
    if (next) {
        next->*Prev = t;
    } else if (tail) {
        *tail = t;
    }
}

template <class T, T* T::*Prev, T* T::*Next>
void list_remove(T* t, T** head, T** tail) {
    if (t->*Prev) {
        t->*Prev->*Next = t->*Next;
    } else if (head) {
        *head = t->*Next;
    }
    if (t->*Next) {
        t->*Next->*Prev = t->*Prev;
    } else if (tail) {
        *tail = t->*Prev;
    }
    t->*Prev = t->*Next = nullptr;
}

static void remove_edge_above(GrTriangulator::Edge* edge) {
    if (!edge || !edge->fBottom) {
        return;
    }
    list_remove<GrTriangulator::Edge,
                &GrTriangulator::Edge::fPrevEdgeAbove,
                &GrTriangulator::Edge::fNextEdgeAbove>(
            edge, &edge->fBottom->fFirstEdgeAbove, &edge->fBottom->fLastEdgeAbove);
}

static void remove_edge_below(GrTriangulator::Edge* edge) {
    if (!edge || !edge->fTop) {
        return;
    }
    list_remove<GrTriangulator::Edge,
                &GrTriangulator::Edge::fPrevEdgeBelow,
                &GrTriangulator::Edge::fNextEdgeBelow>(
            edge, &edge->fTop->fFirstEdgeBelow, &edge->fTop->fLastEdgeBelow);
}

static inline bool coincident(const SkPoint& a, const SkPoint& b) {
    return a == b;
}

static bool rewind_edges(GrTriangulator::EdgeList* activeEdges,
                         GrTriangulator::Vertex** current,
                         GrTriangulator::Vertex* dst,
                         const GrTriangulator::Comparator& c) {
    if (!current || !*current || *current == dst || c.sweep_lt((*current)->fPoint, dst->fPoint)) {
        return true;
    }
    GrTriangulator::Vertex* v = *current;
    while (v && v != dst) {
        v = v->fPrev;
        if (!v) {
            return false;
        }
        for (GrTriangulator::Edge* e = v->fFirstEdgeBelow; e; e = e->fNextEdgeBelow) {
            if (activeEdges && !activeEdges->remove(e)) {
                return false;
            }
        }
        GrTriangulator::Edge* leftEdge = v->fLeftEnclosingEdge;
        for (GrTriangulator::Edge* e = v->fFirstEdgeAbove; e; e = e->fNextEdgeAbove) {
            if (!e || !e->hasTopAndBottom()) {
                return false;
            }
            if (activeEdges && !activeEdges->insert(e, leftEdge)) {
                return false;
            }
            leftEdge = e;
            GrTriangulator::Vertex* top = e->fTop;
            if (!top ||
                (top->fLeftEnclosingEdge && !top->fLeftEnclosingEdge->hasTopAndBottom()) ||
                (top->fRightEnclosingEdge && !top->fRightEnclosingEdge->hasTopAndBottom())) {
                return false;
            }
            if (c.sweep_lt(top->fPoint, dst->fPoint) &&
                ((top->fLeftEnclosingEdge && !top->fLeftEnclosingEdge->isLeftOf(*top)) ||
                 (top->fRightEnclosingEdge && !top->fRightEnclosingEdge->isRightOf(*top)))) {
                dst = top;
            }
        }
    }
    *current = v;
    return true;
}

static bool rewind_if_necessary(GrTriangulator::Edge* edge,
                                GrTriangulator::EdgeList* activeEdges,
                                GrTriangulator::Vertex** current,
                                const GrTriangulator::Comparator& c) {
    if (!activeEdges || !current) {
        return true;
    }
    if (!edge || !edge->hasTopAndBottom()) {
        return false;
    }
    GrTriangulator::Vertex* top = edge->fTop;
    GrTriangulator::Vertex* bottom = edge->fBottom;
    if (edge->fLeft) {
        GrTriangulator::Vertex* leftTop = edge->fLeft->fTop;
        GrTriangulator::Vertex* leftBottom = edge->fLeft->fBottom;
        if (leftTop && leftBottom) {
            if (c.sweep_lt(leftTop->fPoint, top->fPoint) && !edge->fLeft->isLeftOf(*top)) {
                if (!rewind_edges(activeEdges, current, leftTop, c)) return false;
            } else if (c.sweep_lt(top->fPoint, leftTop->fPoint) && !edge->isRightOf(*leftTop)) {
                if (!rewind_edges(activeEdges, current, top, c)) return false;
            } else if (c.sweep_lt(bottom->fPoint, leftBottom->fPoint) && !edge->fLeft->isLeftOf(*bottom)) {
                if (!rewind_edges(activeEdges, current, leftTop, c)) return false;
            } else if (c.sweep_lt(leftBottom->fPoint, bottom->fPoint) && !edge->isRightOf(*leftBottom)) {
                if (!rewind_edges(activeEdges, current, top, c)) return false;
            }
        }
    }
    if (edge->fRight) {
        GrTriangulator::Vertex* rightTop = edge->fRight->fTop;
        GrTriangulator::Vertex* rightBottom = edge->fRight->fBottom;
        if (rightTop && rightBottom) {
            if (c.sweep_lt(rightTop->fPoint, top->fPoint) && !edge->fRight->isRightOf(*top)) {
                if (!rewind_edges(activeEdges, current, rightTop, c)) return false;
            } else if (c.sweep_lt(top->fPoint, rightTop->fPoint) && !edge->isLeftOf(*rightTop)) {
                if (!rewind_edges(activeEdges, current, top, c)) return false;
            } else if (c.sweep_lt(bottom->fPoint, rightBottom->fPoint) && !edge->fRight->isRightOf(*bottom)) {
                if (!rewind_edges(activeEdges, current, rightTop, c)) return false;
            } else if (c.sweep_lt(rightBottom->fPoint, bottom->fPoint) && !edge->isLeftOf(*rightBottom)) {
                if (!rewind_edges(activeEdges, current, top, c)) return false;
            }
        }
    }
    return true;
}

static bool top_collinear(GrTriangulator::Edge* left, GrTriangulator::Edge* right) {
    if (!left || !right || !left->hasTopAndBottom() || !right->hasTopAndBottom()) {
        return false;
    }
    return left->fTop->fPoint == right->fTop->fPoint ||
           !left->isLeftOf(*right->fTop) || !right->isRightOf(*left->fTop);
}

static bool bottom_collinear(GrTriangulator::Edge* left, GrTriangulator::Edge* right) {
    if (!left || !right || !left->hasTopAndBottom() || !right->hasTopAndBottom()) {
        return false;
    }
    return left->fBottom->fPoint == right->fBottom->fPoint ||
           !left->isLeftOf(*right->fBottom) || !right->isRightOf(*left->fBottom);
}

} // namespace

bool GrTriangulator::Comparator::sweep_lt(const SkPoint& a, const SkPoint& b) const {
    return skia_rs_ganesh_tri_sweep_lt(fDirection == Direction::kHorizontal, a, b);
}

bool GrTriangulator::Line::intersect(const Line& other, SkPoint* point) const {
    return skia_rs_ganesh_tri_line_intersect(fA, fB, fC, other.fA, other.fB, other.fC, point);
}

bool GrTriangulator::Edge::intersect(const Edge& other, SkPoint* p, uint8_t* alpha) const {
    if (!hasTopAndBottom() || !other.hasTopAndBottom()) {
        return false;
    }
    uint8_t outAlpha = 0;
    bool hit = skia_rs_ganesh_tri_edge_intersect(
            fLine.fA, fLine.fB, fLine.fC,
            fTop->fPoint, fBottom->fPoint, static_cast<uint8_t>(fType),
            fTop->fAlpha, fBottom->fAlpha,
            other.fLine.fA, other.fLine.fB, other.fLine.fC,
            other.fTop->fPoint, other.fBottom->fPoint, static_cast<uint8_t>(other.fType),
            other.fTop->fAlpha, other.fBottom->fAlpha,
            p, &outAlpha);
    if (hit && alpha) {
        *alpha = outAlpha;
    }
    return hit;
}

void GrTriangulator::VertexList::insert(Vertex* v, Vertex* prev, Vertex* next) {
    list_insert<Vertex, &Vertex::fPrev, &Vertex::fNext>(v, prev, next, &fHead, &fTail);
}

void GrTriangulator::VertexList::remove(Vertex* v) {
    list_remove<Vertex, &Vertex::fPrev, &Vertex::fNext>(v, &fHead, &fTail);
}

void GrTriangulator::EdgeList::insert(Edge* edge, Edge* prev, Edge* next) {
    list_insert<Edge, &Edge::fLeft, &Edge::fRight>(edge, prev, next, &fHead, &fTail);
}

bool GrTriangulator::EdgeList::insert(Edge* edge, Edge* prev) {
    if (this->contains(edge)) {
        return false;
    }
    Edge* next = prev ? prev->fRight : fHead;
    this->insert(edge, prev, next);
    return true;
}

bool GrTriangulator::EdgeList::remove(Edge* edge) {
    if (!this->contains(edge)) {
        return false;
    }
    list_remove<Edge, &Edge::fLeft, &Edge::fRight>(edge, &fHead, &fTail);
    return true;
}

void GrTriangulator::Edge::insertAbove(Vertex* v, const Comparator& c) {
    if (!v || !hasTopAndBottom()) {
        return;
    }
    if (fTop->fPoint == fBottom->fPoint || c.sweep_lt(fBottom->fPoint, fTop->fPoint)) {
        return;
    }
    Edge* prev = nullptr;
    Edge* next;
    for (next = v->fFirstEdgeAbove; next; next = next->fNextEdgeAbove) {
        if (next->isRightOf(*fTop)) {
            break;
        }
        prev = next;
    }
    list_insert<Edge, &Edge::fPrevEdgeAbove, &Edge::fNextEdgeAbove>(
            this, prev, next, &v->fFirstEdgeAbove, &v->fLastEdgeAbove);
}

void GrTriangulator::Edge::insertBelow(Vertex* v, const Comparator& c) {
    if (!v || !hasTopAndBottom()) {
        return;
    }
    if (fTop->fPoint == fBottom->fPoint || c.sweep_lt(fBottom->fPoint, fTop->fPoint)) {
        return;
    }
    Edge* prev = nullptr;
    Edge* next;
    for (next = v->fFirstEdgeBelow; next; next = next->fNextEdgeBelow) {
        if (next->isRightOf(*fBottom)) {
            break;
        }
        prev = next;
    }
    list_insert<Edge, &Edge::fPrevEdgeBelow, &Edge::fNextEdgeBelow>(
            this, prev, next, &v->fFirstEdgeBelow, &v->fLastEdgeBelow);
}

void GrTriangulator::Edge::disconnect() {
    remove_edge_above(this);
    remove_edge_below(this);
}

void GrTriangulator::MonotonePoly::addEdge(Edge* edge) {
    if (fSide == Side::kRight) {
        list_insert<Edge, &Edge::fRightPolyPrev, &Edge::fRightPolyNext>(
                edge, fLastEdge, nullptr, &fFirstEdge, &fLastEdge);
    } else {
        list_insert<Edge, &Edge::fLeftPolyPrev, &Edge::fLeftPolyNext>(
                edge, fLastEdge, nullptr, &fFirstEdge, &fLastEdge);
    }
}

GrTriangulator::Poly::Poly(Vertex* v, int winding)
        : fFirstVertex(v)
        , fWinding(winding)
        , fHead(nullptr)
        , fTail(nullptr)
        , fNext(nullptr)
        , fPartner(nullptr)
        , fCount(0) {}

GrTriangulator::Poly* GrTriangulator::Poly::addEdge(Edge*, Side, GrTriangulator*) {
    return this;
}

GrTriangulator::Edge* GrTriangulator::allocateEdge(Vertex* top, Vertex* bottom, int winding,
                                                   EdgeType type) {
    ++fNumEdges;
    return fAlloc->make<Edge>(top, bottom, winding, type);
}

GrTriangulator::Edge* GrTriangulator::makeEdge(Vertex* prev, Vertex* next, EdgeType type,
                                               const Comparator& c) {
    int winding = c.sweep_lt(prev->fPoint, next->fPoint) ? 1 : -1;
    Vertex* top = winding < 0 ? next : prev;
    Vertex* bottom = winding < 0 ? prev : next;
    return this->allocateEdge(top, bottom, winding, type);
}

GrTriangulator::Edge* GrTriangulator::makeConnectingEdge(Vertex* prev, Vertex* next,
                                                         EdgeType type, const Comparator& c,
                                                         int windingScale) {
    if (!prev || !next || prev->fPoint == next->fPoint) {
        return nullptr;
    }
    Edge* edge = this->makeEdge(prev, next, type, c);
    edge->insertBelow(edge->fTop, c);
    edge->insertAbove(edge->fBottom, c);
    edge->fWinding *= windingScale;
    fMergeCollinearStackCount = 0;
    if (!this->mergeCollinearEdges(edge, nullptr, nullptr, c) || !edge->hasTopAndBottom()) {
        edge->disconnect();
        return nullptr;
    }
    return edge;
}

bool GrTriangulator::setTop(Edge* edge, Vertex* v, EdgeList* activeEdges, Vertex** current,
                            const Comparator& c) const {
    if (!edge || !edge->hasTopAndBottom() || !v) {
        if (edge && activeEdges) {
            activeEdges->remove(edge);
        }
        return false;
    }
    remove_edge_below(edge);
    if (fCollectBreadcrumbTriangles) {
        fBreadcrumbList.append(fAlloc, edge->fTop->fPoint, edge->fBottom->fPoint, v->fPoint,
                               edge->fWinding);
    }
    edge->fTop = v;
    edge->recompute();
    edge->insertBelow(v, c);
    if (!rewind_if_necessary(edge, activeEdges, current, c)) {
        return false;
    }
    return this->mergeCollinearEdges(edge, activeEdges, current, c);
}

bool GrTriangulator::setBottom(Edge* edge, Vertex* v, EdgeList* activeEdges, Vertex** current,
                               const Comparator& c) const {
    if (!edge || !edge->hasTopAndBottom() || !v) {
        if (edge && activeEdges) {
            activeEdges->remove(edge);
        }
        return false;
    }
    remove_edge_above(edge);
    if (fCollectBreadcrumbTriangles) {
        fBreadcrumbList.append(fAlloc, edge->fTop->fPoint, edge->fBottom->fPoint, v->fPoint,
                               edge->fWinding);
    }
    edge->fBottom = v;
    edge->recompute();
    edge->insertAbove(v, c);
    if (!rewind_if_necessary(edge, activeEdges, current, c)) {
        return false;
    }
    return this->mergeCollinearEdges(edge, activeEdges, current, c);
}

bool GrTriangulator::mergeEdgesAbove(Edge* edge, Edge* other, EdgeList* activeEdges,
                                     Vertex** current, const Comparator& c) const {
    if (!edge || !other) {
        return false;
    }
    if (!edge->hasTopAndBottom()) {
        if (activeEdges) activeEdges->remove(edge);
        return false;
    }
    if (!other->hasTopAndBottom()) {
        if (activeEdges) activeEdges->remove(other);
        return false;
    }
    if (coincident(edge->fTop->fPoint, other->fTop->fPoint)) {
        if (!rewind_edges(activeEdges, current, edge->fTop, c)) return false;
        other->fWinding += edge->fWinding;
        edge->disconnect();
        if (activeEdges) activeEdges->remove(edge);
        edge->fTop = edge->fBottom = nullptr;
    } else if (c.sweep_lt(edge->fTop->fPoint, other->fTop->fPoint)) {
        if (!rewind_edges(activeEdges, current, edge->fTop, c)) return false;
        other->fWinding += edge->fWinding;
        if (!this->setBottom(edge, other->fTop, activeEdges, current, c)) return false;
    } else {
        if (!rewind_edges(activeEdges, current, other->fTop, c)) return false;
        edge->fWinding += other->fWinding;
        if (!this->setBottom(other, edge->fTop, activeEdges, current, c)) return false;
    }
    return true;
}

bool GrTriangulator::mergeEdgesBelow(Edge* edge, Edge* other, EdgeList* activeEdges,
                                     Vertex** current, const Comparator& c) const {
    if (!edge || !other) {
        return false;
    }
    if (!edge->hasTopAndBottom()) {
        if (activeEdges) activeEdges->remove(edge);
        return false;
    }
    if (!other->hasTopAndBottom()) {
        if (activeEdges) activeEdges->remove(other);
        return false;
    }
    if (coincident(edge->fBottom->fPoint, other->fBottom->fPoint)) {
        if (!rewind_edges(activeEdges, current, edge->fTop, c)) return false;
        other->fWinding += edge->fWinding;
        edge->disconnect();
        if (activeEdges) activeEdges->remove(edge);
        edge->fTop = edge->fBottom = nullptr;
    } else if (c.sweep_lt(edge->fBottom->fPoint, other->fBottom->fPoint)) {
        if (!rewind_edges(activeEdges, current, other->fTop, c)) return false;
        edge->fWinding += other->fWinding;
        if (!this->setTop(other, edge->fBottom, activeEdges, current, c)) return false;
    } else {
        if (!rewind_edges(activeEdges, current, edge->fTop, c)) return false;
        other->fWinding += edge->fWinding;
        if (!this->setTop(edge, other->fBottom, activeEdges, current, c)) return false;
    }
    return true;
}

bool GrTriangulator::mergeCollinearEdges(Edge* edge, EdgeList* activeEdges, Vertex** current,
                                         const Comparator& c) const {
    static constexpr int kMaxMergeCollinearCalls = 64;
    if (!edge || !edge->hasTopAndBottom()) {
        if (edge && activeEdges) {
            activeEdges->remove(edge);
        }
        return false;
    }
    if (++fMergeCollinearStackCount > kMaxMergeCollinearCalls) {
        return false;
    }
    for (;;) {
        if (!edge->hasTopAndBottom()) {
            if (activeEdges) activeEdges->remove(edge);
            return false;
        }
        if (top_collinear(edge->fPrevEdgeAbove, edge)) {
            if (!this->mergeEdgesAbove(edge->fPrevEdgeAbove, edge, activeEdges, current, c)) {
                return false;
            }
        } else if (top_collinear(edge, edge->fNextEdgeAbove)) {
            if (!this->mergeEdgesAbove(edge->fNextEdgeAbove, edge, activeEdges, current, c)) {
                return false;
            }
        } else if (bottom_collinear(edge->fPrevEdgeBelow, edge)) {
            if (!this->mergeEdgesBelow(edge->fPrevEdgeBelow, edge, activeEdges, current, c)) {
                return false;
            }
        } else if (bottom_collinear(edge, edge->fNextEdgeBelow)) {
            if (!this->mergeEdgesBelow(edge->fNextEdgeBelow, edge, activeEdges, current, c)) {
                return false;
            }
        } else {
            break;
        }
    }
    return true;
}

void GrTriangulator::mergeVertices(Vertex* src, Vertex* dst, VertexList* mesh,
                                   const Comparator& c) const {
    SkASSERT(src && dst && src != dst);
    dst->fAlpha = std::max(src->fAlpha, dst->fAlpha);
    if (src->fPartner) {
        src->fPartner->fPartner = dst;
    }
    while (Edge* edge = src->fFirstEdgeAbove) {
        fMergeCollinearStackCount = 0;
        if (!edge->hasTopAndBottom()) {
            list_remove<Edge, &Edge::fPrevEdgeAbove, &Edge::fNextEdgeAbove>(
                    edge, &src->fFirstEdgeAbove, &src->fLastEdgeAbove);
            remove_edge_below(edge);
            continue;
        }
        std::ignore = this->setBottom(edge, dst, nullptr, nullptr, c);
    }
    while (Edge* edge = src->fFirstEdgeBelow) {
        fMergeCollinearStackCount = 0;
        if (!edge->hasTopAndBottom()) {
            list_remove<Edge, &Edge::fPrevEdgeBelow, &Edge::fNextEdgeBelow>(
                    edge, &src->fFirstEdgeBelow, &src->fLastEdgeBelow);
            remove_edge_above(edge);
            continue;
        }
        std::ignore = this->setTop(edge, dst, nullptr, nullptr, c);
    }
    mesh->remove(src);
    dst->fSynthetic = true;
}

std::tuple<GrTriangulator::Poly*, bool> GrTriangulator::tessellate(const VertexList&,
                                                                   const Comparator&) {
    return {nullptr, true};
}

std::tuple<GrTriangulator::Poly*, bool> GrTriangulator::pathToPolys(float tolerance,
                                                                    const SkRect& clipBounds,
                                                                    bool* isLinear) {
    SkSpan<const SkPathVerb> verbs = fPath.verbs();
    SkSpan<const SkPoint> points = fPath.points();
    SkSpan<const float> conics = fPath.conicWeights();

    bool isAA = fEmitCoverage;
    FfiTriangulateConfig cfg{};
    cfg.fill_type = static_cast<uint8_t>(fPath.getFillType());
    cfg.round_vertices_to_quarter_pixel = fRoundVerticesToQuarterPixel;
    cfg.emit_coverage = fEmitCoverage;
    cfg.preserve_collinear_vertices = fPreserveCollinearVertices;
    cfg.collect_breadcrumb_triangles = fCollectBreadcrumbTriangles;
    cfg.is_aa = isAA;
    cfg.path_bounds = fPath.getBounds();
    cfg.tolerance = tolerance;
    cfg.clip_bounds = clipBounds;

    FfiTriangulateResult* res = skia_rs_ganesh_triangulate_path(
            reinterpret_cast<const uint8_t*>(verbs.data()),
            verbs.size(),
            points.data(),
            points.size(),
            conics.data(),
            conics.size(),
            &cfg);

    if (isLinear) {
        *isLinear = skia_rs_ganesh_tri_is_linear(res);
    }
    if (!skia_rs_ganesh_tri_success(res)) {
        skia_rs_ganesh_tri_free(res);
        return {nullptr, false};
    }

    // Stage 4 breadcrumbs belong to pathToPolys()
    size_t s4Cnt = 0;
    const SkPoint* s4Pts = skia_rs_ganesh_tri_stage4_breadcrumbs(res, &s4Cnt);
    if (s4Pts && s4Cnt > 0) {
        for (size_t i = 0; i < s4Cnt; ++i) {
            fBreadcrumbList.append(fAlloc, s4Pts[3 * i], s4Pts[3 * i + 1], s4Pts[3 * i + 2], 1);
        }
    }

    bool hasPolys = skia_rs_ganesh_tri_has_polys(res);
    int64_t countPts = skia_rs_ganesh_tri_count_points(res);

    // Non-AA callers (such as PathInnerTriangulateOp) test `if (fFanPolys)` to check
    // whether any monotone polygons exist. In AA mode, fOuterMesh may still emit AA
    // triangles even if the inner polygon collapsed, so carry when countPts > 0.
    if (!hasPolys && !(isAA && countPts > 0)) {
        skia_rs_ganesh_tri_free(res);
        return {nullptr, true};
    }

    size_t vlen = 0;
    const float* vfloats = skia_rs_ganesh_tri_vertex_floats(res, &vlen);
    float* arenaFloats = nullptr;
    if (vfloats && vlen > 0) {
        arenaFloats = fAlloc->makeArrayDefault<float>(vlen);
        std::memcpy(arenaFloats, vfloats, vlen * sizeof(float));
    }

    size_t s6Cnt = 0;
    const SkPoint* s6Pts = skia_rs_ganesh_tri_stage6_breadcrumbs(res, &s6Cnt);
    SkPoint* arenaS6 = nullptr;
    if (s6Pts && s6Cnt > 0) {
        arenaS6 = fAlloc->makeArrayDefault<SkPoint>(s6Cnt * 3);
        std::memcpy(arenaS6, s6Pts, s6Cnt * 3 * sizeof(SkPoint));
    }

    ArenaPolyCarrier* carrier = fAlloc->make<ArenaPolyCarrier>(
            countPts, arenaFloats, vlen, arenaS6, s6Cnt, isAA);
    skia_rs_ganesh_tri_free(res);
    return {carrier, true};
}

int64_t GrTriangulator::CountPoints(Poly* polys, SkPathFillType) {
    if (!polys) {
        return 0;
    }
    return static_cast<const ArenaPolyCarrier*>(polys)->countPoints;
}

skgpu::VertexWriter GrTriangulator::polysToTriangles(Poly* polys,
                                                     SkPathFillType,
                                                     skgpu::VertexWriter data) const {
    if (!polys) {
        return data;
    }
    const auto* carrier = static_cast<const ArenaPolyCarrier*>(polys);
    if (carrier->stage6Breadcrumbs && carrier->stage6TriCount > 0) {
        for (size_t i = 0; i < carrier->stage6TriCount; ++i) {
            fBreadcrumbList.append(fAlloc,
                                   carrier->stage6Breadcrumbs[3 * i],
                                   carrier->stage6Breadcrumbs[3 * i + 1],
                                   carrier->stage6Breadcrumbs[3 * i + 2],
                                   1);
        }
    }
    if (carrier->vertexFloats && carrier->vertexFloatCount > 0) {
        data << skgpu::VertexWriter::Array(carrier->vertexFloats,
                                           static_cast<int>(carrier->vertexFloatCount));
    }
    return data;
}

bool GrTriangulator::polysToTriangles(Poly* polys,
                                      GrEagerVertexAllocator* vertexAllocator,
                                      int* vertexCount) const {
    *vertexCount = 0;
    if (!polys) {
        return true;
    }
    const auto* carrier = static_cast<const ArenaPolyCarrier*>(polys);
    int64_t count64 = carrier->countPoints;
    if (0 == count64) {
        return true;
    }
    if (count64 > SK_MaxS32) {
        return false;
    }
    int count = static_cast<int>(count64);
    size_t vertexStride = sizeof(SkPoint);
    if (fEmitCoverage) {
        vertexStride += sizeof(float);
    }
    skgpu::VertexWriter verts = vertexAllocator->lockWriter(vertexStride, count);
    if (!verts) {
        return false;
    }
    skgpu::BufferWriter::Mark start = verts.mark();
    verts = this->polysToTriangles(polys, fPath.getFillType(), std::move(verts));

    int actualCount = static_cast<int>((verts.mark() - start) / vertexStride);
    SkASSERT(actualCount <= count);
    vertexAllocator->unlock(actualCount);
    *vertexCount = actualCount;
    return true;
}

std::tuple<GrTriangulator::Poly*, bool> GrAATriangulator::tessellate(const VertexList&,
                                                                     const Comparator&) {
    return {nullptr, true};
}

bool GrAATriangulator::polysToAATriangles(Poly* polys,
                                          GrEagerVertexAllocator* vertexAllocator,
                                          int* vertexCount) const {
    *vertexCount = 0;
    if (!polys) {
        return true;
    }
    const auto* carrier = static_cast<const ArenaPolyCarrier*>(polys);
    int64_t count64 = carrier->countPoints;
    if (0 == count64) {
        return true;
    }
    if (count64 > SK_MaxS32) {
        return false;
    }
    int count = static_cast<int>(count64);
    size_t vertexStride = sizeof(SkPoint) + sizeof(float);
    skgpu::VertexWriter verts = vertexAllocator->lockWriter(vertexStride, count);
    if (!verts) {
        return false;
    }
    skgpu::BufferWriter::Mark start = verts.mark();
    if (carrier->vertexFloats && carrier->vertexFloatCount > 0) {
        verts << skgpu::VertexWriter::Array(carrier->vertexFloats,
                                            static_cast<int>(carrier->vertexFloatCount));
    }
    int actualCount = static_cast<int>((verts.mark() - start) / vertexStride);
    SkASSERT(actualCount <= count);
    vertexAllocator->unlock(actualCount);
    *vertexCount = actualCount;
    return true;
}

#endif // SK_ENABLE_OPTIMIZE_SIZE
