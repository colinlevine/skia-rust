/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.18 (`skia-rs-graphite-geom`),
// covering:
//   - src/gpu/graphite/geom/AnalyticBlurMask.cpp
//   - src/gpu/graphite/geom/AnalyticRRectBlurMask.cpp
//   - src/gpu/graphite/geom/IntersectionTree.cpp
//   - src/gpu/graphite/geom/Shape.cpp
//   - src/gpu/graphite/geom/Transform.cpp

#include "src/gpu/graphite/geom/AnalyticBlurMask.h"
#include "src/gpu/graphite/geom/AnalyticRRectBlurMask.h"
#include "src/gpu/graphite/geom/IntersectionTree.h"
#include "src/gpu/graphite/geom/Shape.h"
#include "src/gpu/graphite/geom/Transform.h"

#include "include/core/SkArc.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/effects/SkImageFilters.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkMacros.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkPathPriv.h"
#include "src/gpu/BlurUtils.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/Image_Graphite.h" // IWYU pragma: keep
#include "src/gpu/graphite/ProxyCache.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/Surface_Graphite.h"
#include "src/sksl/SkSLUtil.h"

#include <cstdint>
#include <cstring>
#include <utility>

namespace {

struct RsTransformInitOut {
    float inv_m[16];
    uint32_t typ;
    float min_scale_factor;
    float max_scale_factor;
};

struct RsIntersectionTree;

struct RsArcData {
    SkRect oval;
    float start_angle;
    float sweep_angle;
    bool is_wedge;
};

struct RsAnalyticBlurPlan {
    bool valid;
    int32_t shape_type;
    float draw_bounds[4];
    float dev_to_scaled_shape[16];
    float shape_data[4];
    SkV2 blur_data;
    int32_t table_width;
    float quantized_radius;
    float quantized_dev_sigma;
    float solid_radius;
    float texture_radius;
    bool use_half_plane_approx;
    uint32_t circle_key_words[2];
    SkRRect rrect_to_draw;
    SkISize rrect_dimensions;
    float rrect_dev_sigma;
};

extern "C" {

// Transform
void skia_rs_graphite_geom_transform_init(const float* m16, RsTransformInitOut* out);
void skia_rs_graphite_geom_transform_scale_factors(const float* m16,
                                                   uint32_t typ,
                                                   float min_scale,
                                                   float max_scale,
                                                   float px,
                                                   float py,
                                                   float* out_min,
                                                   float* out_max);
float skia_rs_graphite_geom_transform_local_aa_radius(const float* m16,
                                                      uint32_t typ,
                                                      float min_scale,
                                                      float max_scale,
                                                      const float* bounds_vals);
void skia_rs_graphite_geom_transform_map_rect(uint32_t typ,
                                              const float* m16,
                                              const float* rect_vals,
                                              float* out_vals);
void skia_rs_graphite_geom_transform_map_points_v2(const float* m16,
                                                   const SkV2* local_in,
                                                   SkV4* device_out,
                                                   int32_t count);
void skia_rs_graphite_geom_transform_map_points_v4(const float* m16,
                                                   const SkV4* input,
                                                   SkV4* output,
                                                   int32_t count);

// IntersectionTree
RsIntersectionTree* skia_rs_graphite_geom_intersection_tree_new();
void skia_rs_graphite_geom_intersection_tree_free(RsIntersectionTree* tree);
bool skia_rs_graphite_geom_intersection_tree_intersects(const RsIntersectionTree* tree,
                                                      const float* rect_vals);
void skia_rs_graphite_geom_intersection_tree_add_non_intersecting(RsIntersectionTree* tree,
                                                                 const float* rect_vals);

// Shape
void skia_rs_graphite_geom_shape_non_path_bounds(uint8_t shape_type,
                                                 const float* rect_vals,
                                                 const SkRRect* rrect,
                                                 const RsArcData* arc,
                                                 float* out_vals);
bool skia_rs_graphite_geom_shape_conservative_contains_rect(uint8_t shape_type,
                                                            const float* shape_rect_vals,
                                                            const SkRRect* rrect,
                                                            const float* query_vals);
bool skia_rs_graphite_geom_shape_conservative_contains_point(uint8_t shape_type,
                                                             const float* shape_rect_vals,
                                                             const SkRRect* rrect,
                                                             float px,
                                                             float py);
bool skia_rs_graphite_geom_shape_convex(uint8_t shape_type,
                                        bool simple_fill,
                                        float arc_sweep_angle,
                                        bool arc_is_wedge,
                                        bool path_is_convex,
                                        bool path_last_contour_closed);
float skia_rs_graphite_geom_shape_get_inflation_radius(uint8_t shape_type,
                                                       bool arc_is_wedge,
                                                       uint32_t join,
                                                       float miter_limit,
                                                       uint32_t cap,
                                                       float stroke_width);
uint32_t skia_rs_graphite_geom_shape_state_key(uint8_t shape_type,
                                               bool inverted,
                                               uint8_t path_fill_type,
                                               bool include_inverted);
uint16_t skia_rs_graphite_geom_shape_key_size(uint8_t shape_type,
                                              bool path_is_empty,
                                              size_t path_verb_cnt,
                                              size_t path_point_cnt,
                                              size_t path_conic_cnt);
size_t skia_rs_graphite_geom_shape_write_key(uint8_t shape_type,
                                             bool inverted,
                                             bool include_inverted,
                                             const float* rect_vals,
                                             const SkRRect* rrect,
                                             const RsArcData* arc,
                                             uint8_t path_fill_type,
                                             bool path_is_empty,
                                             const uint8_t* path_verbs,
                                             size_t path_verb_cnt,
                                             const SkPoint* path_points,
                                             size_t path_point_cnt,
                                             const float* path_conics,
                                             size_t path_conic_cnt,
                                             uint64_t path_gen_id,
                                             uint32_t* out_key,
                                             size_t out_cap);

// AnalyticBlurMask
bool skia_rs_graphite_geom_analytic_blur_plan(const float* m16,
                                              float dev_sigma,
                                              const SkRRect* src_rrect,
                                              const SkRRect* dev_rrect,
                                              bool float_is_32_bits,
                                              RsAnalyticBlurPlan* out);
bool skia_rs_graphite_geom_analytic_blur_plan_rect(const float* m9,
                                                   float dev_sigma,
                                                   const SkRect* src_rect,
                                                   bool float_is_32_bits,
                                                   RsAnalyticBlurPlan* out);
bool skia_rs_graphite_geom_analytic_blur_plan_circle(const float* m9,
                                                     float dev_sigma,
                                                     const SkRect* src_rect,
                                                     const SkRect* dev_rect,
                                                     RsAnalyticBlurPlan* out);
bool skia_rs_graphite_geom_analytic_blur_plan_rrect(const float* m9,
                                                    float dev_sigma,
                                                    const SkRRect* src_rrect,
                                                    const SkRRect* dev_rrect,
                                                    RsAnalyticBlurPlan* out);

// AnalyticRRectBlurMask
void skia_rs_graphite_geom_rrect_blur_fill_cdf_lut(uint8_t* dst, size_t row_bytes);
bool skia_rs_graphite_geom_rrect_blur_is_circle(const SkRRect* rrect,
                                                float sigma_x,
                                                float sigma_y);
void skia_rs_graphite_geom_rrect_blur_circle_params(const SkRRect* rrect,
                                                    float sigma_x,
                                                    float sigma_y,
                                                    float* out_x,
                                                    float* out_y);

}  // extern "C"

}  // anonymous namespace

namespace skgpu::graphite {

static_assert(static_cast<uint32_t>(Transform::Type::kIdentity) == 0);
static_assert(static_cast<uint32_t>(Transform::Type::kSimpleRectStaysRect) == 1);
static_assert(static_cast<uint32_t>(Transform::Type::kRectStaysRect) == 2);
static_assert(static_cast<uint32_t>(Transform::Type::kAffine) == 3);
static_assert(static_cast<uint32_t>(Transform::Type::kPerspective) == 4);
static_assert(static_cast<uint32_t>(Transform::Type::kInvalid) == 5);

static_assert(static_cast<uint8_t>(Shape::Type::kEmpty) == 0);
static_assert(static_cast<uint8_t>(Shape::Type::kLine) == 1);
static_assert(static_cast<uint8_t>(Shape::Type::kRect) == 2);
static_assert(static_cast<uint8_t>(Shape::Type::kRRect) == 3);
static_assert(static_cast<uint8_t>(Shape::Type::kArc) == 4);
static_assert(static_cast<uint8_t>(Shape::Type::kPath) == 5);
static_assert(sizeof(SkArc) == 7 * sizeof(uint32_t));
static_assert(sizeof(Rect) == 4 * sizeof(float));

// ============================================================================
// 1. Transform
// ============================================================================

Transform::Transform(const SkM44& m) : fM(m) {
    RsTransformInitOut out{};
    skia_rs_graphite_geom_transform_init(SkMatrixPriv::M44ColMajor(m), &out);
    fInvM = SkM44::ColMajor(out.inv_m);
    fType = static_cast<Type>(out.typ);
    fMinScaleFactor = out.min_scale_factor;
    fMaxScaleFactor = out.max_scale_factor;
}

std::pair<float, float> Transform::scaleFactors(const SkV2& p) const {
    SkASSERT(this->valid());
    float mn = 0.f, mx = 0.f;
    skia_rs_graphite_geom_transform_scale_factors(SkMatrixPriv::M44ColMajor(fM),
                                                  static_cast<uint32_t>(fType),
                                                  fMinScaleFactor,
                                                  fMaxScaleFactor,
                                                  p.x,
                                                  p.y,
                                                  &mn,
                                                  &mx);
    return {mn, mx};
}

float Transform::localAARadius(const Rect& bounds) const {
    SkASSERT(this->valid());
    float vals[4];
    bounds.vals().store(vals);
    return skia_rs_graphite_geom_transform_local_aa_radius(SkMatrixPriv::M44ColMajor(fM),
                                                           static_cast<uint32_t>(fType),
                                                           fMinScaleFactor,
                                                           fMaxScaleFactor,
                                                           vals);
}

Rect Transform::mapRect(const Rect& rect) const {
    SkASSERT(this->valid());
    float inVals[4], outVals[4];
    rect.vals().store(inVals);
    skia_rs_graphite_geom_transform_map_rect(static_cast<uint32_t>(fType),
                                             SkMatrixPriv::M44ColMajor(fM),
                                             inVals,
                                             outVals);
    return Rect::FromVals(skvx::float4::Load(outVals));
}

Rect Transform::inverseMapRect(const Rect& rect) const {
    SkASSERT(this->valid());
    float inVals[4], outVals[4];
    rect.vals().store(inVals);
    skia_rs_graphite_geom_transform_map_rect(static_cast<uint32_t>(fType),
                                             SkMatrixPriv::M44ColMajor(fInvM),
                                             inVals,
                                             outVals);
    return Rect::FromVals(skvx::float4::Load(outVals));
}

void Transform::mapPoints(const Rect& localRect, SkV4 deviceOut[4]) const {
    SkASSERT(this->valid());
    SkV2 localCorners[4] = {{localRect.left(), localRect.top()},
                            {localRect.right(), localRect.top()},
                            {localRect.right(), localRect.bot()},
                            {localRect.left(), localRect.bot()}};
    this->mapPoints(localCorners, deviceOut, 4);
}

void Transform::mapPoints(const SkV2* localIn, SkV4* deviceOut, int count) const {
    SkASSERT(this->valid());
    skia_rs_graphite_geom_transform_map_points_v2(
            SkMatrixPriv::M44ColMajor(fM), localIn, deviceOut, count);
}

void Transform::mapPoints(const SkV4* localIn, SkV4* deviceOut, int count) const {
    SkASSERT(this->valid());
    skia_rs_graphite_geom_transform_map_points_v4(
            SkMatrixPriv::M44ColMajor(fM), localIn, deviceOut, count);
}

void Transform::inverseMapPoints(const SkV4* deviceIn, SkV4* localOut, int count) const {
    SkASSERT(this->valid());
    skia_rs_graphite_geom_transform_map_points_v4(
            SkMatrixPriv::M44ColMajor(fInvM), deviceIn, localOut, count);
}

// ============================================================================
// 2. IntersectionTree
// ============================================================================

class IntersectionTree::LeafNode final : public IntersectionTree::Node {
public:
    LeafNode() : fTree(skia_rs_graphite_geom_intersection_tree_new()) {}
    ~LeafNode() override {
        skia_rs_graphite_geom_intersection_tree_free(fTree);
    }

    bool intersects(Rect rect) override {
        float vals[4];
        rect.vals().store(vals);
        return skia_rs_graphite_geom_intersection_tree_intersects(fTree, vals);
    }

    Node* addNonIntersecting(Rect rect, SkArenaAlloc*) override {
        float vals[4];
        rect.vals().store(vals);
        skia_rs_graphite_geom_intersection_tree_add_non_intersecting(fTree, vals);
        return this;
    }

private:
    RsIntersectionTree* fTree;
};

IntersectionTree::IntersectionTree()
        : fRoot(fArena.make<LeafNode>()) {}

// ============================================================================
// 3. Shape
// ============================================================================

Shape& Shape::operator=(const Shape& shape) {
    switch (shape.type()) {
        case Type::kEmpty: this->reset();                         break;
        case Type::kLine:  this->setLine(shape.p0(), shape.p1()); break;
        case Type::kRect:  this->setRect(shape.rect());           break;
        case Type::kRRect: this->setRRect(shape.rrect());         break;
        case Type::kArc:   this->setArc(shape.arc());             break;
        case Type::kPath:  this->setPath(shape.path());           break;
    }

    fInverted = shape.fInverted;
    return *this;
}

bool Shape::conservativeContains(const Rect& rect) const {
    if (fType == Type::kPath) {
        if (this->inverted()) {
            SkPath nonInverted(fPath);
            nonInverted.toggleInverseFillType();
            return nonInverted.conservativelyContainsRect(rect.asSkRect());
        }
        return fPath.conservativelyContainsRect(rect.asSkRect());
    }
    if (fType == Type::kArc && fArc.fType == SkArc::Type::kWedge) {
        SkPath arc = this->asPath();
        if (this->inverted()) {
            arc.toggleInverseFillType();
        }
        return arc.conservativelyContainsRect(rect.asSkRect());
    }

    float shapeRectVals[4] = {};
    if (fType == Type::kRect || fType == Type::kLine) {
        fRect.vals().store(shapeRectVals);
    }
    float queryVals[4];
    rect.vals().store(queryVals);
    return skia_rs_graphite_geom_shape_conservative_contains_rect(
            static_cast<uint8_t>(fType),
            (fType == Type::kRect || fType == Type::kLine) ? shapeRectVals : nullptr,
            fType == Type::kRRect ? &fRRect : nullptr,
            queryVals);
}

bool Shape::conservativeContains(skvx::float2 point) const {
    if (fType == Type::kPath) {
        if (this->inverted()) {
            SkPath nonInverted(fPath);
            nonInverted.toggleInverseFillType();
            return nonInverted.contains(point.x(), point.y());
        }
        return fPath.contains(point.x(), point.y());
    }

    float shapeRectVals[4] = {};
    if (fType == Type::kRect || fType == Type::kLine) {
        fRect.vals().store(shapeRectVals);
    }
    return skia_rs_graphite_geom_shape_conservative_contains_point(
            static_cast<uint8_t>(fType),
            (fType == Type::kRect || fType == Type::kLine) ? shapeRectVals : nullptr,
            fType == Type::kRRect ? &fRRect : nullptr,
            point.x(),
            point.y());
}

bool Shape::convex(bool simpleFill) const {
    const bool isPath = this->isPath();
    const bool isArc = this->isArc();
    return skia_rs_graphite_geom_shape_convex(
            static_cast<uint8_t>(fType),
            simpleFill,
            isArc ? fArc.sweepAngle() : 0.f,
            isArc && fArc.isWedge(),
            isPath && fPath.isConvex(),
            isPath && fPath.isLastContourClosed());
}

Rect Shape::bounds() const {
    if (fType == Type::kPath) {
        return fPath.getBounds();
    }
    float rectVals[4] = {};
    if (fType == Type::kRect || fType == Type::kLine) {
        fRect.vals().store(rectVals);
    }
    RsArcData arcData{};
    if (fType == Type::kArc) {
        arcData = {fArc.fOval, fArc.fStartAngle, fArc.fSweepAngle, fArc.isWedge()};
    }
    float outVals[4];
    skia_rs_graphite_geom_shape_non_path_bounds(
            static_cast<uint8_t>(fType),
            (fType == Type::kRect || fType == Type::kLine) ? rectVals : nullptr,
            fType == Type::kRRect ? &fRRect : nullptr,
            fType == Type::kArc ? &arcData : nullptr,
            outVals);
    return Rect::FromVals(skvx::float4::Load(outVals));
}

SkPath Shape::asPath() const {
    if (fType == Type::kPath) {
        return fPath;
    }

    if (fType == Type::kArc) {
        SkPath out = SkPathPriv::CreateDrawArcPath(fArc, /*isFillNoPathEffect=*/false);
        if (fInverted) {
            out.toggleInverseFillType();
        }
        return out;
    }

    SkPathBuilder builder(this->fillType());
    switch (fType) {
        case Type::kEmpty: break;
        case Type::kLine:  builder.moveTo(fRect.left(), fRect.top())
                                  .lineTo(fRect.right(), fRect.bot()); break;
        case Type::kRect:  builder.addRect(fRect.asSkRect());          break;
        case Type::kRRect: builder.addRRect(fRRect);                   break;
        case Type::kPath:
        case Type::kArc:   SkUNREACHABLE;
    }
    return builder.detach();
}

float Shape::getInflationRadius(SkPaint::Join join,
                                float miterLimit,
                                SkPaint::Cap cap,
                                float strokeWidth) const {
    SkASSERT(miterLimit >= 0.f && strokeWidth > 0.f);
    return skia_rs_graphite_geom_shape_get_inflation_radius(
            static_cast<uint8_t>(fType),
            this->isArc() && this->arc().isWedge(),
            static_cast<uint32_t>(join),
            miterLimit,
            static_cast<uint32_t>(cap),
            strokeWidth);
}

uint16_t Shape::keySize() const {
    const bool isPath = this->isPath();
    return skia_rs_graphite_geom_shape_key_size(
            static_cast<uint8_t>(fType),
            isPath && fPath.isEmpty(),
            isPath ? static_cast<size_t>(fPath.countVerbs()) : 0,
            isPath ? fPath.points().size() : 0,
            isPath ? fPath.conicWeights().size() : 0);
}

void Shape::writeKey(uint32_t* key, bool includeInverted) const {
    const uint16_t sz = this->keySize();
    SkASSERT(sz > 0);

    float rectVals[4] = {};
    if (fType == Type::kRect || fType == Type::kLine) {
        fRect.vals().store(rectVals);
    }
    RsArcData arcData{};
    if (fType == Type::kArc) {
        arcData = {fArc.fOval, fArc.fStartAngle, fArc.fSweepAngle, fArc.isWedge()};
    }

    const bool isPath = this->isPath();
    SkSpan<const SkPathVerb> verbs;
    SkSpan<const SkPoint> pts;
    SkSpan<const float> conics;
    uint64_t genID = 0;
    uint8_t fillType = 0;
    bool pathEmpty = true;
    if (isPath) {
        pathEmpty = fPath.isEmpty();
        fillType = static_cast<uint8_t>(fPath.getFillType());
        if (!pathEmpty) {
            SkASSERT(this->inverted() == fPath.isInverseFillType());
            verbs = fPath.verbs();
            pts = fPath.points();
            conics = fPath.conicWeights();
            genID = fPath.getGenerationID();
        }
    }

    const size_t written = skia_rs_graphite_geom_shape_write_key(
            static_cast<uint8_t>(fType),
            fInverted,
            includeInverted,
            (fType == Type::kRect || fType == Type::kLine) ? rectVals : nullptr,
            fType == Type::kRRect ? &fRRect : nullptr,
            fType == Type::kArc ? &arcData : nullptr,
            fillType,
            pathEmpty,
            reinterpret_cast<const uint8_t*>(verbs.data()),
            verbs.size(),
            pts.data(),
            pts.size(),
            conics.data(),
            conics.size(),
            genID,
            key,
            sz);
    SkASSERT(written == sz);
    (void)written;
}

uint32_t Shape::stateKey(bool includeInverted) const {
    return skia_rs_graphite_geom_shape_state_key(
            static_cast<uint8_t>(fType),
            fInverted,
            this->isPath() ? static_cast<uint8_t>(fPath.getFillType()) : 0,
            includeInverted);
}

// ============================================================================
// 4. AnalyticBlurMask
// ============================================================================

namespace {

sk_sp<TextureProxy> fetch_rect_blur_proxy(Recorder* recorder, int tableWidth) {
    UniqueKey key;
    {
        static const UniqueKey::Domain kRectBlurDomain = UniqueKey::GenerateDomain();
        UniqueKey::Builder builder(&key, kRectBlurDomain, 1, "BlurredRectIntegralTable");
        builder[0] = tableWidth;
    }
    return recorder->priv().proxyCache()->findOrCreateCachedProxy(
            recorder, key, &tableWidth,
            [](const void* context) {
                int tw = *static_cast<const int*>(context);
                return CreateIntegralTable(tw);
            });
}

sk_sp<TextureProxy> fetch_circle_blur_proxy(Recorder* recorder, const RsAnalyticBlurPlan& plan) {
    struct CircleCtx {
        float quantizedRadius;
        float quantizedDevSigma;
        float textureRadius;
        bool useHalfPlaneApprox;
    } ctx{
            plan.quantized_radius,
            plan.quantized_dev_sigma,
            plan.texture_radius,
            plan.use_half_plane_approx,
    };

    UniqueKey key;
    {
        static const UniqueKey::Domain kCircleBlurDomain = UniqueKey::GenerateDomain();
        UniqueKey::Builder builder(&key, kCircleBlurDomain, 2, "BlurredCircleIntegralTable");
        builder[0] = plan.circle_key_words[0];
        builder[1] = plan.circle_key_words[1];
    }
    return recorder->priv().proxyCache()->findOrCreateCachedProxy(
            recorder, key, &ctx,
            [](const void* context) {
                constexpr int kProfileTextureWidth = 512;
                const CircleCtx* p = static_cast<const CircleCtx*>(context);
                if (p->useHalfPlaneApprox) {
                    return CreateHalfPlaneProfile(kProfileTextureWidth);
                } else {
                    const float scale = kProfileTextureWidth / p->textureRadius;
                    return CreateCircleProfile(p->quantizedDevSigma * scale,
                                               p->quantizedRadius * scale,
                                               kProfileTextureWidth);
                }
            });
}

sk_sp<TextureProxy> fetch_rrect_blur_proxy(Recorder* recorder, const RsAnalyticBlurPlan& plan) {
    SK_BEGIN_REQUIRE_DENSE
    struct DerivedParams {
        SkRRect fRRectToDraw;
        SkISize fDimensions;
        float fDevSigma;
    } params;
    SK_END_REQUIRE_DENSE

    params.fRRectToDraw = plan.rrect_to_draw;
    params.fDimensions = plan.rrect_dimensions;
    params.fDevSigma = plan.rrect_dev_sigma;

    static const UniqueKey::Domain kRRectBlurDomain = UniqueKey::GenerateDomain();
    UniqueKey key;
    {
        static constexpr uint16_t kKeySize = sizeof(DerivedParams) / sizeof(uint32_t);
        static_assert(SkIsAlign4(sizeof(DerivedParams)));
        UniqueKey::Builder builder(&key, kRRectBlurDomain, kKeySize, "BlurredRRectNinePatch");
        SK_UNSAFE_TODO(memcpy(&builder[0], &params, sizeof(DerivedParams)));
    }

    return recorder->priv().proxyCache()->findOrCreateCachedProxy(
            recorder, key, &params,
            [](Recorder* r, const void* context) -> sk_sp<Image> {
                const DerivedParams* p = static_cast<const DerivedParams*>(context);
                const SkImageInfo rrectII =
                        SkImageInfo::MakeA8(p->fDimensions.width(), p->fDimensions.height());
                sk_sp<Surface> surface = Surface::MakeScratch(r, rrectII, "BlurredRRectNinePatch",
                                                              Budgeted::kYes, Mipmapped::kNo,
                                                              SkBackingFit::kExact);
                if (!surface) {
                    return nullptr;
                }
                SkPaint blurRRectPaint;
                blurRRectPaint.setImageFilter(
                        SkImageFilters::Blur(p->fDevSigma, p->fDevSigma, nullptr));
                blurRRectPaint.setBlendMode(SkBlendMode::kSrc);
                surface->getCanvas()->drawRRect(p->fRRectToDraw, blurRRectPaint);
                return surface->asImage();
            });
}

}  // anonymous namespace

std::optional<AnalyticBlurMask> AnalyticBlurMask::Make(Recorder* recorder,
                                                       const Transform& localToDeviceTransform,
                                                       float deviceSigma,
                                                       const SkRRect& srcRRect) {
    SkMatrix localToDevice = localToDeviceTransform;
    const auto devRRect = srcRRect.transform(localToDevice);

    RsAnalyticBlurPlan plan{};
    const bool floatIs32Bits = recorder->priv().caps()->shaderCaps()->fFloatIs32Bits;
    if (!skia_rs_graphite_geom_analytic_blur_plan(
                SkMatrixPriv::M44ColMajor(localToDeviceTransform.matrix()),
                deviceSigma,
                &srcRRect,
                devRRect.has_value() ? &(*devRRect) : nullptr,
                floatIs32Bits,
                &plan) ||
        !plan.valid) {
        return std::nullopt;
    }

    sk_sp<TextureProxy> proxy;
    const ShapeType shapeType = static_cast<ShapeType>(plan.shape_type);
    switch (shapeType) {
        case ShapeType::kRect:
            proxy = fetch_rect_blur_proxy(recorder, plan.table_width);
            break;
        case ShapeType::kCircle:
            proxy = fetch_circle_blur_proxy(recorder, plan);
            break;
        case ShapeType::kRRect:
            proxy = fetch_rrect_blur_proxy(recorder, plan);
            break;
    }
    if (!proxy) {
        return std::nullopt;
    }

    return AnalyticBlurMask(Rect::FromVals(skvx::float4::Load(plan.draw_bounds)),
                            SkM44::ColMajor(plan.dev_to_scaled_shape),
                            shapeType,
                            Rect::FromVals(skvx::float4::Load(plan.shape_data)),
                            plan.blur_data,
                            std::move(proxy));
}

std::optional<AnalyticBlurMask> AnalyticBlurMask::MakeRect(Recorder* recorder,
                                                           const SkMatrix& localToDevice,
                                                           float devSigma,
                                                           const SkRect& srcRect) {
    float m9[9];
    localToDevice.get9(m9);
    RsAnalyticBlurPlan plan{};
    const bool floatIs32Bits = recorder->priv().caps()->shaderCaps()->fFloatIs32Bits;
    if (!skia_rs_graphite_geom_analytic_blur_plan_rect(
                m9, devSigma, &srcRect, floatIs32Bits, &plan) ||
        !plan.valid) {
        return std::nullopt;
    }
    sk_sp<TextureProxy> proxy = fetch_rect_blur_proxy(recorder, plan.table_width);
    if (!proxy) {
        return std::nullopt;
    }
    return AnalyticBlurMask(Rect::FromVals(skvx::float4::Load(plan.draw_bounds)),
                            SkM44::ColMajor(plan.dev_to_scaled_shape),
                            ShapeType::kRect,
                            Rect::FromVals(skvx::float4::Load(plan.shape_data)),
                            plan.blur_data,
                            std::move(proxy));
}

std::optional<AnalyticBlurMask> AnalyticBlurMask::MakeCircle(Recorder* recorder,
                                                             const SkMatrix& localToDevice,
                                                             float devSigma,
                                                             const SkRect& srcRect,
                                                             const SkRect& devRect) {
    float m9[9];
    localToDevice.get9(m9);
    RsAnalyticBlurPlan plan{};
    if (!skia_rs_graphite_geom_analytic_blur_plan_circle(
                m9, devSigma, &srcRect, &devRect, &plan) ||
        !plan.valid) {
        return std::nullopt;
    }
    sk_sp<TextureProxy> proxy = fetch_circle_blur_proxy(recorder, plan);
    if (!proxy) {
        return std::nullopt;
    }
    return AnalyticBlurMask(Rect::FromVals(skvx::float4::Load(plan.draw_bounds)),
                            SkM44::ColMajor(plan.dev_to_scaled_shape),
                            ShapeType::kCircle,
                            Rect::FromVals(skvx::float4::Load(plan.shape_data)),
                            plan.blur_data,
                            std::move(proxy));
}

std::optional<AnalyticBlurMask> AnalyticBlurMask::MakeRRect(Recorder* recorder,
                                                            const SkMatrix& localToDevice,
                                                            float devSigma,
                                                            const SkRRect& srcRRect,
                                                            const SkRRect& devRRect) {
    float m9[9];
    localToDevice.get9(m9);
    RsAnalyticBlurPlan plan{};
    if (!skia_rs_graphite_geom_analytic_blur_plan_rrect(
                m9, devSigma, &srcRRect, &devRRect, &plan) ||
        !plan.valid) {
        return std::nullopt;
    }
    sk_sp<TextureProxy> proxy = fetch_rrect_blur_proxy(recorder, plan);
    if (!proxy) {
        return std::nullopt;
    }
    return AnalyticBlurMask(Rect::FromVals(skvx::float4::Load(plan.draw_bounds)),
                            SkM44::ColMajor(plan.dev_to_scaled_shape),
                            ShapeType::kRRect,
                            Rect::FromVals(skvx::float4::Load(plan.shape_data)),
                            plan.blur_data,
                            std::move(proxy));
}

// ============================================================================
// 5. AnalyticRRectBlurMask
// ============================================================================

std::optional<AnalyticRRectBlurMask> AnalyticRRectBlurMask::Make(
        Recorder* recorder,
        const Transform& /*localToDeviceTransform*/,
        SkV2 localSigma,
        const SkRRect& srcRRect) {
    UniqueKey key;
    {
        static const UniqueKey::Domain kCdfLutDomain = UniqueKey::GenerateDomain();
        UniqueKey::Builder builder(&key, kCdfLutDomain, 0, "AnalyticRRectBlurCdfLut");
    }
    sk_sp<TextureProxy> cdfLut = recorder->priv().proxyCache()->findOrCreateCachedProxy(
            recorder, key, nullptr,
            [](const void*) -> SkBitmap {
                constexpr int kCdfLutWidth = 256;
                constexpr int kCdfLutHeight = 32;
                SkBitmap bmp;
                if (!bmp.tryAllocPixels(SkImageInfo::Make(kCdfLutWidth,
                                                          kCdfLutHeight,
                                                          kR8_unorm_SkColorType,
                                                          kOpaque_SkAlphaType))) {
                    return bmp;
                }
                skia_rs_graphite_geom_rrect_blur_fill_cdf_lut(
                        static_cast<uint8_t*>(bmp.getPixels()), bmp.rowBytes());
                bmp.setImmutable();
                return bmp;
            });

    if (!cdfLut) {
        return std::nullopt;
    }

    return AnalyticRRectBlurMask(srcRRect, localSigma, std::move(cdfLut));
}

bool AnalyticRRectBlurMask::isCircleBlur() const {
    return skia_rs_graphite_geom_rrect_blur_is_circle(&fRRect, fLocalSigma.x, fLocalSigma.y);
}

SkV2 AnalyticRRectBlurMask::circleParams() const {
    SkASSERT(this->isCircleBlur());
    SkV2 out{};
    skia_rs_graphite_geom_rrect_blur_circle_params(
            &fRRect, fLocalSigma.x, fLocalSigma.y, &out.x, &out.y);
    return out;
}

}  // namespace skgpu::graphite
