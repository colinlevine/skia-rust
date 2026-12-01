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

#include <cmath>
#include <cstdint>
#include <cstring>
#include <optional>
#include <utility>

using namespace skia_private;

namespace {

struct FfiPointVec;

struct FfiQuad {
    float x[4];
    float y[4];
    float w[4];
    int32_t quad_type;
};

struct FfiDrawQuad {
    FfiQuad device;
    FfiQuad local;
    uint32_t edge_flags;
};

struct FfiVertices {
    float x[4];
    float y[4];
    float w[4];
    float u[4];
    float v[4];
    float r[4];
    int32_t uvr_count;
};

struct FfiEdgeVectors {
    float x2d[4];
    float y2d[4];
    float dx[4];
    float dy[4];
    float inv_lengths[4];
    float cos_theta[4];
    float inv_sin_theta[4];
};

struct FfiOutsetRequest {
    float edge_distances[4];
    bool inset_degenerate;
    bool outset_degenerate;
};

struct FfiEdgeEquations {
    float a[4];
    float b[4];
    float c[4];
};

struct FfiTessellationHelper {
    FfiVertices original;
    FfiEdgeVectors edge_vectors;
    int32_t device_type;
    int32_t local_type;
    FfiOutsetRequest outset_request;
    FfiEdgeEquations edge_equations;
    bool vertices_valid;
    bool outset_request_valid;
    bool edge_equations_valid;
};

struct FfiLineSegment {
    SkPoint p1;
    SkPoint p2;
};

struct FfiArc {
    SkRect oval;
    float start_angle;
    float sweep_angle;
    bool is_wedge;
};

struct FfiRRect {
    SkRect rect;
    SkPoint radii[4];
    int32_t rtype;
};

struct FfiShapeData {
    uint8_t shape_type;
    uint8_t start;
    bool cw;
    bool inverted;
    SkPoint point;
    SkRect rect;
    FfiRRect rrect;
    FfiArc arc;
    FfiLineSegment line;
};

struct FfiSimplifyStrokeResult {
    bool shape_changed;
    bool set_simple_fill;
    bool drop_path_effect;
    bool set_stroke_only;
    bool set_stroke_params;
    int32_t new_cap;
    int32_t new_join;
    bool new_closed;
    bool simplified;
};

} // namespace

extern "C" {

// GrPathUtils
float skia_rs_ganesh_scale_tolerance_to_src(float dev_tol, const float* view_m9,
                                            const SkRect* path_bounds);
uint32_t skia_rs_ganesh_quadratic_point_count(const SkPoint* points, float tol);
uint32_t skia_rs_ganesh_generate_quadratic_points(SkPoint p0, SkPoint p1, SkPoint p2,
                                                  float tol_sqd, SkPoint* out_points,
                                                  uint32_t points_left);
uint32_t skia_rs_ganesh_cubic_point_count(const SkPoint* points, float tol);
uint32_t skia_rs_ganesh_generate_cubic_points(SkPoint p0, SkPoint p1, SkPoint p2, SkPoint p3,
                                              float tol_sqd, SkPoint* out_points,
                                              uint32_t points_left);
void skia_rs_ganesh_quad_uv_matrix_set(const SkPoint* q_pts, float* out_m6);
void skia_rs_ganesh_get_conic_klm(const SkPoint* p, float weight, float* out_klm9);
FfiPointVec* skia_rs_ganesh_convert_cubic_to_quads(const SkPoint* p, float tol_scale);
FfiPointVec* skia_rs_ganesh_convert_cubic_to_quads_constrain_to_tangents(
        const SkPoint* p, float tol_scale, int32_t dir);
const SkPoint* skia_rs_ganesh_point_vec_data(const FfiPointVec* v, size_t* out_len);
void skia_rs_ganesh_point_vec_free(FfiPointVec* v);

// GrQuad & GrQuadUtils
void skia_rs_ganesh_quad_make_from_rect(const SkRect* rect, const float* m9, FfiQuad* out_quad);
void skia_rs_ganesh_quad_make_from_sk_quad(const SkPoint* pts, const float* m9, FfiQuad* out_quad);
bool skia_rs_ganesh_quad_aa_has_effect_on_rect(const FfiQuad* q, uint32_t edge_flags);
bool skia_rs_ganesh_quad_as_rect(const FfiQuad* q, SkRect* out_rect);
void skia_rs_ganesh_quad_projected_bounds(const FfiQuad* q, SkRect* out_rect);
void skia_rs_ganesh_quad_resolve_aa_type(uint32_t requested_aa_type, uint32_t requested_edge_flags,
                                         const FfiQuad* quad, uint32_t* out_aa_type,
                                         uint32_t* out_edge_flags);
int32_t skia_rs_ganesh_quad_clip_to_w0(FfiDrawQuad* quad_inout, FfiDrawQuad* extra_vertices);
bool skia_rs_ganesh_quad_crop_to_rect(const SkRect* crop_rect, bool crop_aa,
                                      FfiDrawQuad* quad_inout, bool compute_local);
bool skia_rs_ganesh_quad_will_use_hairline(const FfiQuad* q, uint32_t aa_type, uint32_t edge_flags);

void skia_rs_ganesh_tess_helper_reset(FfiTessellationHelper* helper, const FfiQuad* device_quad,
                                      const FfiQuad* local_quad);
void skia_rs_ganesh_tess_helper_inset(FfiTessellationHelper* helper, const float* edge_distances,
                                      FfiQuad* device_inset, FfiQuad* local_inset,
                                      float* out_coverage4);
void skia_rs_ganesh_tess_helper_outset(FfiTessellationHelper* helper, const float* edge_distances,
                                       FfiQuad* device_outset, FfiQuad* local_outset);
void skia_rs_ganesh_tess_helper_get_edge_equations(FfiTessellationHelper* helper, float* out_a4,
                                                   float* out_b4, float* out_c4);
void skia_rs_ganesh_tess_helper_get_edge_lengths(const FfiTessellationHelper* helper,
                                                 float* out_len4);
bool skia_rs_ganesh_tess_helper_is_subpixel(FfiTessellationHelper* helper);

// GrShape & GrStyledShape
uint32_t skia_rs_ganesh_shape_state_key(uint8_t shape_type, uint32_t path_fill_type,
                                        bool inverted, uint8_t start, bool cw);
bool skia_rs_ganesh_shape_simplify_non_path(FfiShapeData* data, uint32_t flags);
void skia_rs_ganesh_shape_simplify_point(FfiShapeData* data, SkPoint pt, uint32_t flags);
void skia_rs_ganesh_shape_simplify_line(FfiShapeData* data, SkPoint p1, SkPoint p2, uint32_t flags);
void skia_rs_ganesh_shape_simplify_rect(FfiShapeData* data, SkRect rect, bool cw, uint8_t start,
                                        uint32_t flags);
void skia_rs_ganesh_shape_simplify_rrect(FfiShapeData* data, FfiRRect rrect, bool cw, uint8_t start,
                                         uint32_t flags);
void skia_rs_ganesh_shape_finalize_winding(FfiShapeData* data, uint32_t flags);
void skia_rs_ganesh_shape_bounds(const FfiShapeData* data, SkRect* out_rect);
uint32_t skia_rs_ganesh_shape_segment_mask(const FfiShapeData* data);
bool skia_rs_ganesh_shape_closed(const FfiShapeData* data);
bool skia_rs_ganesh_shape_conservative_contains_rect(const FfiShapeData* data, const SkRect* rect);
bool skia_rs_ganesh_shape_conservative_contains_point(const FfiShapeData* data, SkPoint pt);

bool skia_rs_ganesh_styled_apply_fill_inversion(bool original_is_inverted, int32_t inversion);
int32_t skia_rs_ganesh_styled_path_key_from_data_size(size_t verb_cnt, size_t point_cnt,
                                                      size_t conic_weight_cnt);
size_t skia_rs_ganesh_styled_write_path_key_from_data(const uint8_t* verbs, size_t verb_cnt,
                                                      const SkPoint* points, size_t point_cnt,
                                                      const float* conics, size_t conic_cnt,
                                                      uint32_t* out_key, size_t out_cap);
uint16_t skia_rs_ganesh_styled_unstyled_key_size(uint8_t shape_type, uint64_t gen_id,
                                                 size_t path_verb_cnt, size_t path_point_cnt,
                                                 size_t path_conic_cnt);
size_t skia_rs_ganesh_styled_write_non_path_unstyled_key(const FfiShapeData* data,
                                                         uint32_t* out_key, size_t out_cap);
bool skia_rs_ganesh_styled_check_nested_rects_margins(const SkRect* outer, const SkRect* inner);
uint32_t skia_rs_ganesh_styled_simplify_flags(bool is_simple_fill, bool has_path_effect,
                                              bool is_arc, int32_t cap);
FfiSimplifyStrokeResult skia_rs_ganesh_styled_simplify_stroke(
        FfiShapeData* data, bool has_path_effect, bool has_non_dash_path_effect, bool is_dashed,
        const float* dash_intervals, size_t dash_interval_cnt, bool is_simple_fill,
        int32_t stroke_style, float stroke_width, int32_t cap, int32_t join, float miter,
        bool closed);

} // extern "C"

namespace {

inline void matrix_to_9(const SkMatrix& m, float out[9]) {
    m.get9(out);
}

inline FfiQuad to_ffi_quad(const GrQuad& q) {
    FfiQuad out;
    std::memcpy(out.x, q.xs(), sizeof(out.x));
    std::memcpy(out.y, q.ys(), sizeof(out.y));
    std::memcpy(out.w, q.ws(), sizeof(out.w));
    out.quad_type = static_cast<int32_t>(q.quadType());
    return out;
}

inline GrQuad from_ffi_quad(const FfiQuad& q) {
    GrQuad out;
    std::memcpy(out.xs(), q.x, sizeof(q.x));
    std::memcpy(out.ys(), q.y, sizeof(q.y));
    if (static_cast<GrQuad::Type>(q.quad_type) == GrQuad::Type::kPerspective) {
        std::memcpy(out.ws(), q.w, sizeof(q.w));
    }
    out.setQuadType(static_cast<GrQuad::Type>(q.quad_type));
    return out;
}

inline FfiDrawQuad to_ffi_draw_quad(const DrawQuad& dq) {
    FfiDrawQuad out;
    out.device = to_ffi_quad(dq.fDevice);
    out.local = to_ffi_quad(dq.fLocal);
    out.edge_flags = static_cast<uint32_t>(dq.fEdgeFlags);
    return out;
}

inline void from_ffi_draw_quad(const FfiDrawQuad& dq, DrawQuad* out) {
    out->fDevice = from_ffi_quad(dq.device);
    out->fLocal = from_ffi_quad(dq.local);
    out->fEdgeFlags = static_cast<GrQuadAAFlags>(dq.edge_flags);
}

inline FfiRRect to_ffi_rrect(const SkRRect& rr) {
    FfiRRect out{};
    out.rect = rr.rect();
    for (int i = 0; i < 4; ++i) {
        out.radii[i] = rr.radii(static_cast<SkRRect::Corner>(i));
    }
    out.rtype = static_cast<int32_t>(rr.getType());
    return out;
}

inline SkRRect from_ffi_rrect(const FfiRRect& rr) {
    SkRRect out;
    out.setRectRadii(rr.rect, rr.radii);
    return out;
}

inline FfiShapeData shape_to_ffi(const GrShape& s) {
    FfiShapeData d{};
    d.shape_type = static_cast<uint8_t>(s.type());
    d.start = static_cast<uint8_t>(s.startIndex());
    d.cw = (s.dir() == SkPathDirection::kCW);
    d.inverted = s.inverted();
    switch (s.type()) {
        case GrShape::Type::kPoint:
            d.point = s.point();
            break;
        case GrShape::Type::kRect:
            d.rect = s.rect();
            break;
        case GrShape::Type::kRRect:
            d.rrect = to_ffi_rrect(s.rrect());
            break;
        case GrShape::Type::kArc:
            d.arc.oval = s.arc().fOval;
            d.arc.start_angle = s.arc().fStartAngle;
            d.arc.sweep_angle = s.arc().fSweepAngle;
            d.arc.is_wedge = s.arc().isWedge();
            break;
        case GrShape::Type::kLine:
            d.line.p1 = s.line().fP1;
            d.line.p2 = s.line().fP2;
            break;
        case GrShape::Type::kEmpty:
        case GrShape::Type::kPath:
            break;
    }
    return d;
}

inline void apply_ffi_to_shape(const FfiShapeData& d, GrShape* s) {
    auto newType = static_cast<GrShape::Type>(d.shape_type);
    SkPathDirection dir = d.cw ? SkPathDirection::kCW : SkPathDirection::kCCW;
    switch (newType) {
        case GrShape::Type::kEmpty:
            s->reset();
            break;
        case GrShape::Type::kPoint:
            s->setPoint(d.point);
            break;
        case GrShape::Type::kLine:
            s->setLine({d.line.p1, d.line.p2});
            break;
        case GrShape::Type::kRect:
            s->setRect(d.rect);
            s->setPathWindingParams(dir, d.start);
            break;
        case GrShape::Type::kRRect:
            s->setRRect(from_ffi_rrect(d.rrect));
            s->setPathWindingParams(dir, d.start);
            break;
        case GrShape::Type::kArc:
            s->setArc(SkArc::Make(d.arc.oval, d.arc.start_angle, d.arc.sweep_angle,
                                  d.arc.is_wedge ? SkArc::Type::kWedge : SkArc::Type::kArc));
            break;
        case GrShape::Type::kPath:
            // Path payload is managed directly on GrShape.
            break;
    }
    s->setInverted(d.inverted);
}

} // namespace

// ============================================================================
// 1. GrPathUtils
// ============================================================================

SkScalar GrPathUtils::scaleToleranceToSrc(SkScalar devTol,
                                          const SkMatrix& viewM,
                                          const SkRect& pathBounds) {
    float m9[9];
    matrix_to_9(viewM, m9);
    return skia_rs_ganesh_scale_tolerance_to_src(devTol, m9, &pathBounds);
}

uint32_t GrPathUtils::quadraticPointCount(const SkPoint points[], SkScalar tol) {
    return skia_rs_ganesh_quadratic_point_count(points, tol);
}

uint32_t GrPathUtils::generateQuadraticPoints(const SkPoint& p0,
                                              const SkPoint& p1,
                                              const SkPoint& p2,
                                              SkScalar tolSqd,
                                              SkPoint** points,
                                              uint32_t pointsLeft) {
    uint32_t written = skia_rs_ganesh_generate_quadratic_points(
            p0, p1, p2, tolSqd, *points, pointsLeft);
    *points += written;
    return written;
}

uint32_t GrPathUtils::cubicPointCount(const SkPoint points[], SkScalar tol) {
    return skia_rs_ganesh_cubic_point_count(points, tol);
}

uint32_t GrPathUtils::generateCubicPoints(const SkPoint& p0,
                                          const SkPoint& p1,
                                          const SkPoint& p2,
                                          const SkPoint& p3,
                                          SkScalar tolSqd,
                                          SkPoint** points,
                                          uint32_t pointsLeft) {
    uint32_t written = skia_rs_ganesh_generate_cubic_points(
            p0, p1, p2, p3, tolSqd, *points, pointsLeft);
    *points += written;
    return written;
}

void GrPathUtils::QuadUVMatrix::set(const SkPoint qPts[3]) {
    skia_rs_ganesh_quad_uv_matrix_set(qPts, fM);
}

void GrPathUtils::getConicKLM(const SkPoint p[3], const SkScalar weight, SkMatrix* out) {
    float klm[9];
    skia_rs_ganesh_get_conic_klm(p, weight, klm);
    out->set9(klm);
}

void GrPathUtils::convertCubicToQuads(const SkPoint p[4],
                                      SkScalar tolScale,
                                      TArray<SkPoint, true>* quads) {
    FfiPointVec* vec = skia_rs_ganesh_convert_cubic_to_quads(p, tolScale);
    size_t len = 0;
    const SkPoint* data = skia_rs_ganesh_point_vec_data(vec, &len);
    if (data && len > 0) {
        quads->push_back_n(static_cast<int>(len), data);
    }
    skia_rs_ganesh_point_vec_free(vec);
}

void GrPathUtils::convertCubicToQuadsConstrainToTangents(const SkPoint p[4],
                                                         SkScalar tolScale,
                                                         SkPathFirstDirection dir,
                                                         TArray<SkPoint, true>* quads) {
    int32_t d = 2;
    if (dir == SkPathFirstDirection::kCW) {
        d = 0;
    } else if (dir == SkPathFirstDirection::kCCW) {
        d = 1;
    }
    FfiPointVec* vec = skia_rs_ganesh_convert_cubic_to_quads_constrain_to_tangents(p, tolScale, d);
    size_t len = 0;
    const SkPoint* data = skia_rs_ganesh_point_vec_data(vec, &len);
    if (data && len > 0) {
        quads->push_back_n(static_cast<int>(len), data);
    }
    skia_rs_ganesh_point_vec_free(vec);
}

// ============================================================================
// 2. GrQuad & GrQuadUtils
// ============================================================================

GrQuad GrQuad::MakeFromRect(const SkRect& rect, const SkMatrix& m) {
    float m9[9];
    matrix_to_9(m, m9);
    FfiQuad q{};
    skia_rs_ganesh_quad_make_from_rect(&rect, m9, &q);
    return from_ffi_quad(q);
}

GrQuad GrQuad::MakeFromSkQuad(const SkPoint pts[4], const SkMatrix& matrix) {
    float m9[9];
    matrix_to_9(matrix, m9);
    FfiQuad q{};
    skia_rs_ganesh_quad_make_from_sk_quad(pts, m9, &q);
    return from_ffi_quad(q);
}

bool GrQuad::aaHasEffectOnRect(GrQuadAAFlags edgeFlags) const {
    FfiQuad q = to_ffi_quad(*this);
    return skia_rs_ganesh_quad_aa_has_effect_on_rect(&q, static_cast<uint32_t>(edgeFlags));
}

bool GrQuad::asRect(SkRect* rect) const {
    FfiQuad q = to_ffi_quad(*this);
    return skia_rs_ganesh_quad_as_rect(&q, rect);
}

SkRect GrQuad::projectedBounds() const {
    FfiQuad q = to_ffi_quad(*this);
    SkRect out{};
    skia_rs_ganesh_quad_projected_bounds(&q, &out);
    return out;
}

namespace GrQuadUtils {

void ResolveAAType(GrAAType requestedAAType, GrQuadAAFlags requestedEdgeFlags,
                   const GrQuad& quad, GrAAType* outAAtype, GrQuadAAFlags* outEdgeFlags) {
    FfiQuad q = to_ffi_quad(quad);
    uint32_t outAA = 0;
    uint32_t outFlags = 0;
    skia_rs_ganesh_quad_resolve_aa_type(static_cast<uint32_t>(requestedAAType),
                                        static_cast<uint32_t>(requestedEdgeFlags),
                                        &q, &outAA, &outFlags);
    *outAAtype = static_cast<GrAAType>(outAA);
    *outEdgeFlags = static_cast<GrQuadAAFlags>(outFlags);
}

int ClipToW0(DrawQuad* quad, DrawQuad* extraVertices) {
    FfiDrawQuad dq = to_ffi_draw_quad(*quad);
    FfiDrawQuad extra = to_ffi_draw_quad(*extraVertices);
    int res = skia_rs_ganesh_quad_clip_to_w0(&dq, &extra);
    from_ffi_draw_quad(dq, quad);
    from_ffi_draw_quad(extra, extraVertices);
    return res;
}

bool CropToRect(const SkRect& cropRect, GrAA cropAA, DrawQuad* quad, bool computeLocal) {
    FfiDrawQuad dq = to_ffi_draw_quad(*quad);
    bool res = skia_rs_ganesh_quad_crop_to_rect(&cropRect, cropAA == GrAA::kYes, &dq, computeLocal);
    from_ffi_draw_quad(dq, quad);
    return res;
}

bool WillUseHairline(const GrQuad& quad, GrAAType aaType, GrQuadAAFlags edgeFlags) {
    FfiQuad q = to_ffi_quad(quad);
    return skia_rs_ganesh_quad_will_use_hairline(&q, static_cast<uint32_t>(aaType),
                                                 static_cast<uint32_t>(edgeFlags));
}

namespace {

inline void store4(const skvx::float4& v, float dst[4]) { v.store(dst); }
inline skvx::float4 load4(const float src[4]) { return skvx::float4::Load(src); }

inline FfiTessellationHelper helper_to_ffi(
        const skvx::float4& ox, const skvx::float4& oy, const skvx::float4& ow,
        const skvx::float4& ou, const skvx::float4& ov, const skvx::float4& orr, int uvrCount,
        const skvx::float4& x2d, const skvx::float4& y2d, const skvx::float4& dx,
        const skvx::float4& dy, const skvx::float4& invLen, const skvx::float4& cosT,
        const skvx::float4& invSinT, GrQuad::Type devType, GrQuad::Type locType,
        const skvx::float4& ed, bool insetDegen, bool outsetDegen,
        const skvx::float4& ea, const skvx::float4& eb, const skvx::float4& ec,
        bool vv, bool orv, bool eev) {
    FfiTessellationHelper h{};
    store4(ox, h.original.x);
    store4(oy, h.original.y);
    store4(ow, h.original.w);
    store4(ou, h.original.u);
    store4(ov, h.original.v);
    store4(orr, h.original.r);
    h.original.uvr_count = uvrCount;
    store4(x2d, h.edge_vectors.x2d);
    store4(y2d, h.edge_vectors.y2d);
    store4(dx, h.edge_vectors.dx);
    store4(dy, h.edge_vectors.dy);
    store4(invLen, h.edge_vectors.inv_lengths);
    store4(cosT, h.edge_vectors.cos_theta);
    store4(invSinT, h.edge_vectors.inv_sin_theta);
    h.device_type = static_cast<int32_t>(devType);
    h.local_type = static_cast<int32_t>(locType);
    store4(ed, h.outset_request.edge_distances);
    h.outset_request.inset_degenerate = insetDegen;
    h.outset_request.outset_degenerate = outsetDegen;
    store4(ea, h.edge_equations.a);
    store4(eb, h.edge_equations.b);
    store4(ec, h.edge_equations.c);
    h.vertices_valid = vv;
    h.outset_request_valid = orv;
    h.edge_equations_valid = eev;
    return h;
}

} // namespace

void TessellationHelper::reset(const GrQuad& deviceQuad, const GrQuad* localQuad) {
    FfiTessellationHelper h{};
    FfiQuad dq = to_ffi_quad(deviceQuad);
    FfiQuad lq{};
    const FfiQuad* lqPtr = nullptr;
    if (localQuad) {
        lq = to_ffi_quad(*localQuad);
        lqPtr = &lq;
    }
    skia_rs_ganesh_tess_helper_reset(&h, &dq, lqPtr);

    fOriginal.fX = load4(h.original.x);
    fOriginal.fY = load4(h.original.y);
    fOriginal.fW = load4(h.original.w);
    fOriginal.fU = load4(h.original.u);
    fOriginal.fV = load4(h.original.v);
    fOriginal.fR = load4(h.original.r);
    fOriginal.fUVRCount = h.original.uvr_count;

    fEdgeVectors.fX2D = load4(h.edge_vectors.x2d);
    fEdgeVectors.fY2D = load4(h.edge_vectors.y2d);
    fEdgeVectors.fDX = load4(h.edge_vectors.dx);
    fEdgeVectors.fDY = load4(h.edge_vectors.dy);
    fEdgeVectors.fInvLengths = load4(h.edge_vectors.inv_lengths);
    fEdgeVectors.fCosTheta = load4(h.edge_vectors.cos_theta);
    fEdgeVectors.fInvSinTheta = load4(h.edge_vectors.inv_sin_theta);

    fDeviceType = static_cast<GrQuad::Type>(h.device_type);
    fLocalType = static_cast<GrQuad::Type>(h.local_type);
    fOutsetRequestValid = h.outset_request_valid;
    fEdgeEquationsValid = h.edge_equations_valid;
    fVerticesValid = h.vertices_valid;
}

skvx::float4 TessellationHelper::inset(const skvx::float4& edgeDistances,
                                       GrQuad* deviceInset, GrQuad* localInset) {
    FfiTessellationHelper h = helper_to_ffi(
            fOriginal.fX, fOriginal.fY, fOriginal.fW,
            fOriginal.fU, fOriginal.fV, fOriginal.fR, fOriginal.fUVRCount,
            fEdgeVectors.fX2D, fEdgeVectors.fY2D, fEdgeVectors.fDX, fEdgeVectors.fDY,
            fEdgeVectors.fInvLengths, fEdgeVectors.fCosTheta, fEdgeVectors.fInvSinTheta,
            fDeviceType, fLocalType,
            fOutsetRequest.fEdgeDistances, fOutsetRequest.fInsetDegenerate,
            fOutsetRequest.fOutsetDegenerate,
            fEdgeEquations.fA, fEdgeEquations.fB, fEdgeEquations.fC,
            fVerticesValid, fOutsetRequestValid, fEdgeEquationsValid);

    float dists[4];
    edgeDistances.store(dists);
    FfiQuad devOut{};
    FfiQuad locOut{};
    float cov[4] = {1.f, 1.f, 1.f, 1.f};
    skia_rs_ganesh_tess_helper_inset(&h, dists, &devOut, localInset ? &locOut : nullptr, cov);

    // Sync cached lazy fields back into C++ TessellationHelper
    fOutsetRequest.fEdgeDistances = load4(h.outset_request.edge_distances);
    fOutsetRequest.fInsetDegenerate = h.outset_request.inset_degenerate;
    fOutsetRequest.fOutsetDegenerate = h.outset_request.outset_degenerate;
    fOutsetRequestValid = h.outset_request_valid;
    fEdgeEquations.fA = load4(h.edge_equations.a);
    fEdgeEquations.fB = load4(h.edge_equations.b);
    fEdgeEquations.fC = load4(h.edge_equations.c);
    fEdgeEquationsValid = h.edge_equations_valid;

    *deviceInset = from_ffi_quad(devOut);
    if (localInset) {
        *localInset = from_ffi_quad(locOut);
    }
    return load4(cov);
}

void TessellationHelper::outset(const skvx::float4& edgeDistances,
                                GrQuad* deviceOutset, GrQuad* localOutset) {
    FfiTessellationHelper h = helper_to_ffi(
            fOriginal.fX, fOriginal.fY, fOriginal.fW,
            fOriginal.fU, fOriginal.fV, fOriginal.fR, fOriginal.fUVRCount,
            fEdgeVectors.fX2D, fEdgeVectors.fY2D, fEdgeVectors.fDX, fEdgeVectors.fDY,
            fEdgeVectors.fInvLengths, fEdgeVectors.fCosTheta, fEdgeVectors.fInvSinTheta,
            fDeviceType, fLocalType,
            fOutsetRequest.fEdgeDistances, fOutsetRequest.fInsetDegenerate,
            fOutsetRequest.fOutsetDegenerate,
            fEdgeEquations.fA, fEdgeEquations.fB, fEdgeEquations.fC,
            fVerticesValid, fOutsetRequestValid, fEdgeEquationsValid);

    float dists[4];
    edgeDistances.store(dists);
    FfiQuad devOut{};
    FfiQuad locOut{};
    skia_rs_ganesh_tess_helper_outset(&h, dists, &devOut, localOutset ? &locOut : nullptr);

    fOutsetRequest.fEdgeDistances = load4(h.outset_request.edge_distances);
    fOutsetRequest.fInsetDegenerate = h.outset_request.inset_degenerate;
    fOutsetRequest.fOutsetDegenerate = h.outset_request.outset_degenerate;
    fOutsetRequestValid = h.outset_request_valid;
    fEdgeEquations.fA = load4(h.edge_equations.a);
    fEdgeEquations.fB = load4(h.edge_equations.b);
    fEdgeEquations.fC = load4(h.edge_equations.c);
    fEdgeEquationsValid = h.edge_equations_valid;

    *deviceOutset = from_ffi_quad(devOut);
    if (localOutset) {
        *localOutset = from_ffi_quad(locOut);
    }
}

void TessellationHelper::getEdgeEquations(skvx::float4* a, skvx::float4* b, skvx::float4* c) {
    FfiTessellationHelper h = helper_to_ffi(
            fOriginal.fX, fOriginal.fY, fOriginal.fW,
            fOriginal.fU, fOriginal.fV, fOriginal.fR, fOriginal.fUVRCount,
            fEdgeVectors.fX2D, fEdgeVectors.fY2D, fEdgeVectors.fDX, fEdgeVectors.fDY,
            fEdgeVectors.fInvLengths, fEdgeVectors.fCosTheta, fEdgeVectors.fInvSinTheta,
            fDeviceType, fLocalType,
            fOutsetRequest.fEdgeDistances, fOutsetRequest.fInsetDegenerate,
            fOutsetRequest.fOutsetDegenerate,
            fEdgeEquations.fA, fEdgeEquations.fB, fEdgeEquations.fC,
            fVerticesValid, fOutsetRequestValid, fEdgeEquationsValid);

    float ea[4], eb[4], ec[4];
    skia_rs_ganesh_tess_helper_get_edge_equations(&h, ea, eb, ec);

    fEdgeEquations.fA = load4(h.edge_equations.a);
    fEdgeEquations.fB = load4(h.edge_equations.b);
    fEdgeEquations.fC = load4(h.edge_equations.c);
    fEdgeEquationsValid = h.edge_equations_valid;

    *a = load4(ea);
    *b = load4(eb);
    *c = load4(ec);
}

skvx::float4 TessellationHelper::getEdgeLengths() {
    FfiTessellationHelper h = helper_to_ffi(
            fOriginal.fX, fOriginal.fY, fOriginal.fW,
            fOriginal.fU, fOriginal.fV, fOriginal.fR, fOriginal.fUVRCount,
            fEdgeVectors.fX2D, fEdgeVectors.fY2D, fEdgeVectors.fDX, fEdgeVectors.fDY,
            fEdgeVectors.fInvLengths, fEdgeVectors.fCosTheta, fEdgeVectors.fInvSinTheta,
            fDeviceType, fLocalType,
            fOutsetRequest.fEdgeDistances, fOutsetRequest.fInsetDegenerate,
            fOutsetRequest.fOutsetDegenerate,
            fEdgeEquations.fA, fEdgeEquations.fB, fEdgeEquations.fC,
            fVerticesValid, fOutsetRequestValid, fEdgeEquationsValid);

    float lens[4];
    skia_rs_ganesh_tess_helper_get_edge_lengths(&h, lens);
    return load4(lens);
}

bool TessellationHelper::isSubpixel() {
    FfiTessellationHelper h = helper_to_ffi(
            fOriginal.fX, fOriginal.fY, fOriginal.fW,
            fOriginal.fU, fOriginal.fV, fOriginal.fR, fOriginal.fUVRCount,
            fEdgeVectors.fX2D, fEdgeVectors.fY2D, fEdgeVectors.fDX, fEdgeVectors.fDY,
            fEdgeVectors.fInvLengths, fEdgeVectors.fCosTheta, fEdgeVectors.fInvSinTheta,
            fDeviceType, fLocalType,
            fOutsetRequest.fEdgeDistances, fOutsetRequest.fInsetDegenerate,
            fOutsetRequest.fOutsetDegenerate,
            fEdgeEquations.fA, fEdgeEquations.fB, fEdgeEquations.fC,
            fVerticesValid, fOutsetRequestValid, fEdgeEquationsValid);

    bool res = skia_rs_ganesh_tess_helper_is_subpixel(&h);
    fEdgeEquations.fA = load4(h.edge_equations.a);
    fEdgeEquations.fB = load4(h.edge_equations.b);
    fEdgeEquations.fC = load4(h.edge_equations.c);
    fEdgeEquationsValid = h.edge_equations_valid;
    return res;
}

} // namespace GrQuadUtils

// ============================================================================
// 3. GrShape
// ============================================================================

GrShape& GrShape::operator=(const GrShape& shape) {
    switch (shape.type()) {
        case Type::kEmpty:
            this->reset();
            break;
        case Type::kPoint:
            this->setPoint(shape.fPoint);
            break;
        case Type::kRect:
            this->setRect(shape.fRect);
            break;
        case Type::kRRect:
            this->setRRect(shape.fRRect);
            break;
        case Type::kPath:
            this->setPath(shape.fPath);
            break;
        case Type::kArc:
            this->setArc(shape.fArc);
            break;
        case Type::kLine:
            this->setLine(shape.fLine);
            break;
    }
    fStart = shape.fStart;
    fCW = shape.fCW;
    fInverted = shape.fInverted;
    return *this;
}

uint32_t GrShape::stateKey() const {
    uint32_t fillType = this->isPath() ? static_cast<uint32_t>(fPath.getFillType()) : 0;
    return skia_rs_ganesh_shape_state_key(static_cast<uint8_t>(fType), fillType,
                                          fInverted, fStart, fCW);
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
        this->simplifyRRect(SkRRect::MakeOval(info->fBounds),
                            info->fDirection, info->fStartIndex * 2, flags);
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

void GrShape::simplifyRRect(const SkRRect& rrect, SkPathDirection dir, unsigned start,
                            unsigned flags) {
    FfiShapeData d = shape_to_ffi(*this);
    skia_rs_ganesh_shape_simplify_rrect(&d, to_ffi_rrect(rrect),
                                        dir == SkPathDirection::kCW,
                                        static_cast<uint8_t>(start), flags);
    apply_ffi_to_shape(d, this);
}

void GrShape::simplifyRect(const SkRect& rect, SkPathDirection dir, unsigned start,
                           unsigned flags) {
    FfiShapeData d = shape_to_ffi(*this);
    skia_rs_ganesh_shape_simplify_rect(&d, rect,
                                       dir == SkPathDirection::kCW,
                                       static_cast<uint8_t>(start), flags);
    apply_ffi_to_shape(d, this);
}

void GrShape::simplifyLine(const SkPoint& p1, const SkPoint& p2, unsigned flags) {
    FfiShapeData d = shape_to_ffi(*this);
    skia_rs_ganesh_shape_simplify_line(&d, p1, p2, flags);
    apply_ffi_to_shape(d, this);
}

void GrShape::simplifyPoint(const SkPoint& point, unsigned flags) {
    FfiShapeData d = shape_to_ffi(*this);
    skia_rs_ganesh_shape_simplify_point(&d, point, flags);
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
    if (this->isPath()) {
        return fPath.conservativelyContainsRect(rect);
    }
    if (this->isArc()) {
        if (fArc.fType == SkArc::Type::kWedge) {
            SkPath arc = this->asPath();
            return arc.conservativelyContainsRect(rect);
        }
        return false;
    }
    FfiShapeData d = shape_to_ffi(*this);
    return skia_rs_ganesh_shape_conservative_contains_rect(&d, &rect);
}

bool GrShape::conservativeContains(const SkPoint& point) const {
    if (this->isPath()) {
        return fPath.contains(point.fX, point.fY);
    }
    FfiShapeData d = shape_to_ffi(*this);
    return skia_rs_ganesh_shape_conservative_contains_point(&d, point);
}

bool GrShape::closed() const {
    if (this->isPath()) {
        return SkPathPriv::IsClosedSingleContour(fPath);
    }
    FfiShapeData d = shape_to_ffi(*this);
    return skia_rs_ganesh_shape_closed(&d);
}

bool GrShape::convex(bool simpleFill) const {
    switch (this->type()) {
        case Type::kEmpty:
        case Type::kRect:
        case Type::kRRect:
            return true;
        case Type::kPath:
            return (simpleFill || fPath.isLastContourClosed()) && fPath.isConvex();
        case Type::kArc:
            return SkPathPriv::DrawArcIsConvex(fArc.fSweepAngle, fArc.fType, simpleFill);
        case Type::kPoint:
        case Type::kLine:
            return false;
    }
    SkUNREACHABLE;
}

SkRect GrShape::bounds() const {
    if (this->isPath()) {
        return fPath.getBounds();
    }
    FfiShapeData d = shape_to_ffi(*this);
    SkRect out{};
    skia_rs_ganesh_shape_bounds(&d, &out);
    return out;
}

uint32_t GrShape::segmentMask() const {
    if (this->isPath()) {
        return fPath.getSegmentMasks();
    }
    FfiShapeData d = shape_to_ffi(*this);
    return skia_rs_ganesh_shape_segment_mask(&d);
}

SkPath GrShape::asPath(bool simpleFill) const {
    SkPathBuilder builder;
    if (!this->isPath() && !this->isArc()) {
        builder.setFillType(kDefaultFillType);
        if (fInverted) {
            builder.toggleInverseFillType();
        }
    }

    switch (this->type()) {
        case Type::kEmpty:
            break;
        case Type::kPoint:
            builder.moveTo(fPoint);
            builder.lineTo(fPoint);
            break;
        case Type::kRect:
            builder.addRect(fRect, this->dir(), this->startIndex());
            break;
        case Type::kRRect:
            builder.addRRect(fRRect, this->dir(), this->startIndex());
            break;
        case Type::kPath:
            return fPath;
        case Type::kArc: {
            SkPath path = SkPathPriv::CreateDrawArcPath(fArc, simpleFill);
            if (fInverted) {
                path.toggleInverseFillType();
            }
            return path;
        }
        case Type::kLine:
            builder.moveTo(fLine.fP1);
            builder.lineTo(fLine.fP2);
            break;
    }
    return builder.detach();
}

// ============================================================================
// 4. GrStyledShape
// ============================================================================

GrStyledShape& GrStyledShape::operator=(const GrStyledShape& that) {
    fShape      = that.fShape;
    fStyle      = that.fStyle;
    fGenID      = that.fGenID;
    fSimplified = that.fSimplified;

    fInheritedKey.reset(that.fInheritedKey.count());
    sk_careful_memcpy(fInheritedKey.get(), that.fInheritedKey.get(),
                      sizeof(uint32_t) * fInheritedKey.count());
    if (that.fInheritedPathForListeners.has_value()) {
        fInheritedPathForListeners = *that.fInheritedPathForListeners;
    } else {
        fInheritedPathForListeners.reset();
    }
    return *this;
}

GrStyledShape GrStyledShape::MakeFilled(const GrStyledShape& original, FillInversion inversion) {
    bool newIsInverted = skia_rs_ganesh_styled_apply_fill_inversion(
            original.fShape.inverted(), static_cast<int32_t>(inversion));
    if (original.style().isSimpleFill() && newIsInverted == original.fShape.inverted()) {
        return original;
    }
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
    if (this->isEmpty() && !fStyle.hasNonDashPathEffect()) {
        return SkRect::MakeEmpty();
    }
    SkRect bounds;
    fStyle.adjustBounds(&bounds, this->bounds());
    return bounds;
}

uint16_t GrStyledShape::unstyledKeySize() const {
    if (fInheritedKey.count()) {
        return SkTo<uint16_t>(fInheritedKey.count());
    }
    size_t verbs = 0, pts = 0, conics = 0;
    if (fShape.isPath()) {
        verbs = fShape.path().countVerbs();
        pts = fShape.path().points().size();
        conics = fShape.path().conicWeights().size();
    }
    return skia_rs_ganesh_styled_unstyled_key_size(
            static_cast<uint8_t>(fShape.type()), fGenID, verbs, pts, conics);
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
        int32_t dataKeySize = skia_rs_ganesh_styled_path_key_from_data_size(
                verbs.size(), points.size(), conics.size());
        if (dataKeySize >= 0) {
            skia_rs_ganesh_styled_write_path_key_from_data(
                    reinterpret_cast<const uint8_t*>(verbs.data()), verbs.size(),
                    points.data(), points.size(),
                    conics.data(), conics.size(),
                    key, static_cast<size_t>(dataKeySize));
        } else {
            std::memcpy(key, &fGenID, sizeof(uint64_t));
        }
        return;
    }
    FfiShapeData d = shape_to_ffi(fShape);
    skia_rs_ganesh_styled_write_non_path_unstyled_key(&d, key, this->unstyledKeySize());
}

void GrStyledShape::setInheritedKey(const GrStyledShape& parent, GrStyle::Apply apply,
                                    SkScalar scale) {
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
        if (parent.knownToBeClosed()) {
            styleKeyFlags |= GrStyle::kClosed_KeyFlag;
        }
        if (parent.asLine(nullptr, nullptr)) {
            styleKeyFlags |= GrStyle::kNoJoins_KeyFlag;
        }
        int styleCnt = GrStyle::KeySize(parent.fStyle, apply, styleKeyFlags);
        if (styleCnt < 0 || parentCnt + styleCnt > kInheritedKeyLimit) {
            fGenID = 0;
            return;
        }
        fInheritedKey.reset(parentCnt + styleCnt);
        if (useParentGeoKey) {
            parent.writeUnstyledKey(fInheritedKey.get());
        } else {
            std::memcpy(fInheritedKey.get(), parent.fInheritedKey.get(),
                        parentCnt * sizeof(uint32_t));
        }
        GrStyle::WriteKey(fInheritedKey.get() + parentCnt, parent.fStyle, apply, scale,
                          styleKeyFlags);
    }
}

const SkPath* GrStyledShape::originalPathForListeners() const {
    if (fInheritedPathForListeners.has_value()) {
        return &fInheritedPathForListeners.value();
    } else if (fShape.isPath() && !fShape.path().isVolatile()) {
        return &fShape.path();
    }
    return nullptr;
}

void GrStyledShape::addGenIDChangeListener(sk_sp<SkIDChangeListener> listener) const {
    if (const auto* lp = this->originalPathForListeners()) {
        SkPathPriv::AddGenIDChangeListener(*lp, std::move(listener));
    }
}

GrStyledShape GrStyledShape::MakeArc(const SkArc& arc,
                                     const GrStyle& style,
                                     DoSimplify doSimplify) {
    GrStyledShape result;
    result.fShape.setArc(
            SkArc::Make(arc.fOval.makeSorted(), arc.fStartAngle, arc.fSweepAngle, arc.fType));
    result.fStyle = style;
    if (doSimplify == DoSimplify::kYes) {
        result.simplify();
    }
    return result;
}

GrStyledShape::GrStyledShape(const GrStyledShape& that)
        : fShape(that.fShape)
        , fStyle(that.fStyle)
        , fGenID(that.fGenID)
        , fSimplified(that.fSimplified) {
    fInheritedKey.reset(that.fInheritedKey.count());
    sk_careful_memcpy(fInheritedKey.get(), that.fInheritedKey.get(),
                      sizeof(uint32_t) * fInheritedKey.count());
    if (that.fInheritedPathForListeners.has_value()) {
        fInheritedPathForListeners = *that.fInheritedPathForListeners;
    }
}

GrStyledShape::GrStyledShape(const GrStyledShape& parent, GrStyle::Apply apply, SkScalar scale) {
    SkASSERT(scale > 0 && std::isfinite(scale));
    if (!parent.style().applies() ||
        (GrStyle::Apply::kPathEffectOnly == apply && !parent.style().pathEffect())) {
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
        } else {
            srcForPathEffect = &tmpPath.emplace(parent.asPath());
        }
        SkStrokeRec strokeRec = parent.fStyle.strokeRec();
        if (!parent.fStyle.applyPathEffectToPath(&fShape.path(), &strokeRec, *srcForPathEffect,
                                                 scale)) {
            tmpParent.emplace(*srcForPathEffect, GrStyle(strokeRec, nullptr));
            *this = tmpParent->applyStyle(apply, scale);
            return;
        }
        SkASSERT(scale == strokeRec.getResScale());
        if (GrStyle::Apply::kPathEffectAndStrokeRec == apply && strokeRec.needToApply()) {
            tmpParent.emplace(fShape.path(), GrStyle(strokeRec, nullptr));
            tmpParent->setInheritedKey(parent, GrStyle::Apply::kPathEffectOnly, scale);
            if (!tmpPath.has_value()) {
                tmpPath.emplace();
            }
            tmpPath = tmpParent->asPath();
            SkStrokeRec::InitStyle fillOrHairline;
            if (tmpParent->style().applies()) {
                SkAssertResult(tmpParent->style().applyToPath(&fShape.path(), &fillOrHairline,
                                                              tmpPath.value(), scale));
            } else if (tmpParent->style().isSimpleFill()) {
                fillOrHairline = SkStrokeRec::kFill_InitStyle;
            } else {
                SkASSERT(tmpParent->style().isSimpleHairline());
                fillOrHairline = SkStrokeRec::kHairline_InitStyle;
            }
            fStyle.resetToInitStyle(fillOrHairline);
            parentForKey = &tmpParent.value();
        } else {
            fStyle = GrStyle(strokeRec, nullptr);
        }
    } else {
        const SkPath* srcForParentStyle;
        if (parent.fShape.isPath()) {
            srcForParentStyle = &parent.fShape.path();
        } else {
            srcForParentStyle = &tmpPath.emplace(parent.asPath());
        }
        SkStrokeRec::InitStyle fillOrHairline;
        SkASSERT(parent.fStyle.applies());
        SkASSERT(!parent.fStyle.pathEffect());
        SkAssertResult(parent.fStyle.applyToPath(&fShape.path(), &fillOrHairline,
                                                 *srcForParentStyle, scale));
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
    if (!fShape.isRRect() && !fShape.isRect()) {
        return false;
    }
    if (rrect) {
        *rrect = fShape.isRect() ? SkRRect::MakeRect(fShape.rect()) : fShape.rrect();
    }
    if (inverted) {
        *inverted = fShape.inverted();
    }
    return true;
}

bool GrStyledShape::asLine(SkPoint pts[2], bool* inverted) const {
    if (!fShape.isLine()) {
        return false;
    }
    if (pts) {
        pts[0] = fShape.line().fP1;
        pts[1] = fShape.line().fP2;
    }
    if (inverted) {
        *inverted = fShape.inverted();
    }
    return true;
}

bool GrStyledShape::asNestedRects(SkRect rects[2]) const {
    if (!fShape.isPath()) {
        return false;
    }
    if (fShape.path().isInverseFillType()) {
        return false;
    }
    SkPathDirection dirs[2];
    if (!SkPathPriv::IsNestedFillRects(fShape.path(), rects, dirs)) {
        return false;
    }
    if (SkPathFillType::kWinding == fShape.path().getFillType() && dirs[0] == dirs[1]) {
        return false;
    }
    return skia_rs_ganesh_styled_check_nested_rects_margins(&rects[0], &rects[1]);
}

namespace {

class AutoRestoreInverseness {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    AutoRestoreInverseness(GrShape* shape, const GrStyle& style)
            : fShape(shape), fInverted(!style.isDashed() && fShape->inverted()) {}

    ~AutoRestoreInverseness() {
        fShape->setInverted(fInverted);
        SkASSERT(!fShape->isPath() || fInverted == fShape->path().isInverseFillType());
    }

private:
    GrShape* fShape;
    bool fInverted;
};

} // namespace

void GrStyledShape::simplify() {
    AutoRestoreInverseness ari(&fShape, fStyle);

    unsigned simplifyFlags = skia_rs_ganesh_styled_simplify_flags(
            fStyle.isSimpleFill(),
            fStyle.hasPathEffect(),
            fShape.isArc(),
            static_cast<int32_t>(fStyle.strokeRec().getCap()));

    GrShape::Type oldType = fShape.type();
    fClosed = fShape.simplify(simplifyFlags);
    fSimplified = oldType != fShape.type();

    if (fShape.isPath()) {
        if (fInheritedKey.count() || fShape.path().isVolatile()) {
            fGenID = 0;
        } else {
            fGenID = fShape.path().getGenerationID();
        }
        if (!fStyle.hasNonDashPathEffect() &&
            (fStyle.strokeRec().getStyle() == SkStrokeRec::kStroke_Style ||
             fStyle.strokeRec().getStyle() == SkStrokeRec::kHairline_Style ||
             fShape.path().isConvex())) {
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

    FfiSimplifyStrokeResult res = skia_rs_ganesh_styled_simplify_stroke(
            &d,
            fStyle.hasPathEffect(),
            fStyle.hasNonDashPathEffect(),
            fStyle.isDashed(),
            dashIntervals,
            dashCount,
            fStyle.isSimpleFill(),
            static_cast<int32_t>(fStyle.strokeRec().getStyle()),
            fStyle.strokeRec().getWidth(),
            static_cast<int32_t>(fStyle.strokeRec().getCap()),
            static_cast<int32_t>(fStyle.strokeRec().getJoin()),
            fStyle.strokeRec().getMiter(),
            fClosed);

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
        rec.setStrokeParams(static_cast<SkPaint::Cap>(res.new_cap),
                            static_cast<SkPaint::Join>(res.new_join),
                            fStyle.strokeRec().getMiter());
        fStyle = GrStyle(rec, nullptr);
    }
    if (res.shape_changed) {
        apply_ffi_to_shape(d, &fShape);
    }
    if (res.set_simple_fill) {
        fStyle = GrStyle::SimpleFill();
    }
    if (res.simplified) {
        fSimplified = true;
    }
}
