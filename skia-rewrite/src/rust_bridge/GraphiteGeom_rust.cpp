/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (`skia-rs-graphite-geom`):
//   AnalyticBlurMask, AnalyticRRectBlurMask, IntersectionTree, Shape, Transform.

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
#include "src/rust_bridge/gen/skia_rs_graphite_geom.h"
#include "src/sksl/SkSLUtil.h"

#include <cstdint>
#include <cstring>
#include <utility>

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
static_assert(sizeof(Rect) == sizeof(FfiRectVals));
static_assert(sizeof(SkRRect) == sizeof(FfiRRect));
static_assert(sizeof(SkV2) == 2 * sizeof(float));
static_assert(sizeof(SkV4) == 4 * sizeof(float));
static_assert(sizeof(SkPoint) == 2 * sizeof(float));
static_assert(sizeof(SkRect) == 4 * sizeof(float));

namespace {

inline FfiRectVals to_ffi_rect(const Rect& r) {
    FfiRectVals out;
    r.vals().store(out.v);
    return out;
}

inline Rect from_ffi_rect(const FfiRectVals& r) {
    return Rect::FromVals(skvx::float4::Load(r.v));
}

inline const uint8_t* raw_rrect(const SkRRect* rr) {
    return reinterpret_cast<const uint8_t*>(rr);
}

inline SkRRect from_ffi_rrect(const FfiRRect& rr) {
    SkRRect out;
    std::memcpy(static_cast<void*>(&out), &rr, sizeof(SkRRect));
    return out;
}

inline FfiArcData to_ffi_arc(const SkArc& a) {
    return FfiArcData{{a.fOval.fLeft, a.fOval.fTop, a.fOval.fRight, a.fOval.fBottom},
                      a.fStartAngle,
                      a.fSweepAngle,
                      a.isWedge()};
}

}  // anonymous namespace

// ============================================================================
// 1. Transform
// ============================================================================

Transform::Transform(const SkM44& m) : fM(m) {
    FfiTransformInitOut out = skia_rs_graphite_geom_transform_init(SkMatrixPriv::M44ColMajor(m));
    fInvM = SkM44::ColMajor(out.inv_m);
    fType = static_cast<Type>(out.typ);
    fMinScaleFactor = out.min_scale_factor;
    fMaxScaleFactor = out.max_scale_factor;
}

std::pair<float, float> Transform::scaleFactors(const SkV2& p) const {
    SkASSERT(this->valid());
    FfiFloat2 s = skia_rs_graphite_geom_transform_scale_factors(
            SkMatrixPriv::M44ColMajor(fM), static_cast<uint32_t>(fType),
            fMinScaleFactor, fMaxScaleFactor, p.x, p.y);
    return {s.x, s.y};
}

float Transform::localAARadius(const Rect& bounds) const {
    SkASSERT(this->valid());
    return skia_rs_graphite_geom_transform_local_aa_radius(
            SkMatrixPriv::M44ColMajor(fM), static_cast<uint32_t>(fType),
            fMinScaleFactor, fMaxScaleFactor, to_ffi_rect(bounds));
}

Rect Transform::mapRect(const Rect& rect) const {
    SkASSERT(this->valid());
    return from_ffi_rect(skia_rs_graphite_geom_transform_map_rect(
            static_cast<uint32_t>(fType), SkMatrixPriv::M44ColMajor(fM), to_ffi_rect(rect)));
}

Rect Transform::inverseMapRect(const Rect& rect) const {
    SkASSERT(this->valid());
    return from_ffi_rect(skia_rs_graphite_geom_transform_map_rect(
            static_cast<uint32_t>(fType), SkMatrixPriv::M44ColMajor(fInvM), to_ffi_rect(rect)));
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
            SkMatrixPriv::M44ColMajor(fM),
            reinterpret_cast<const float*>(localIn),
            reinterpret_cast<float*>(deviceOut),
            count);
}

void Transform::mapPoints(const SkV4* localIn, SkV4* deviceOut, int count) const {
    SkASSERT(this->valid());
    skia_rs_graphite_geom_transform_map_points_v4(
            SkMatrixPriv::M44ColMajor(fM),
            reinterpret_cast<const float*>(localIn),
            reinterpret_cast<float*>(deviceOut),
            count);
}

void Transform::inverseMapPoints(const SkV4* deviceIn, SkV4* localOut, int count) const {
    SkASSERT(this->valid());
    skia_rs_graphite_geom_transform_map_points_v4(
            SkMatrixPriv::M44ColMajor(fInvM),
            reinterpret_cast<const float*>(deviceIn),
            reinterpret_cast<float*>(localOut),
            count);
}

// ============================================================================
// 2. IntersectionTree
// ============================================================================

class IntersectionTree::LeafNode final : public IntersectionTree::Node {
public:
    LeafNode() : fTree(skia_rs_graphite_geom_intersection_tree_new()) {}
    ~LeafNode() override { skia_rs_graphite_geom_intersection_tree_free(fTree); }

    bool intersects(Rect rect) override {
        return skia_rs_graphite_geom_intersection_tree_intersects(fTree, to_ffi_rect(rect));
    }

    Node* addNonIntersecting(Rect rect, SkArenaAlloc*) override {
        skia_rs_graphite_geom_intersection_tree_add_non_intersecting(fTree, to_ffi_rect(rect));
        return this;
    }

private:
    ::IntersectionTree* fTree;
};

IntersectionTree::IntersectionTree() : fRoot(fArena.make<LeafNode>()) {}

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
    FfiRectVals sr = (fType == Type::kRect || fType == Type::kLine) ? to_ffi_rect(fRect) : FfiRectVals{};
    return skia_rs_graphite_geom_shape_conservative_contains_rect(
            static_cast<uint8_t>(fType),
            (fType == Type::kRect || fType == Type::kLine) ? sr.v : nullptr,
            fType == Type::kRRect ? raw_rrect(&fRRect) : nullptr,
            to_ffi_rect(rect));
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
    FfiRectVals sr = (fType == Type::kRect || fType == Type::kLine) ? to_ffi_rect(fRect) : FfiRectVals{};
    return skia_rs_graphite_geom_shape_conservative_contains_point(
            static_cast<uint8_t>(fType),
            (fType == Type::kRect || fType == Type::kLine) ? sr.v : nullptr,
            fType == Type::kRRect ? raw_rrect(&fRRect) : nullptr,
            point.x(), point.y());
}

bool Shape::convex(bool simpleFill) const {
    const bool isPath = this->isPath();
    const bool isArc = this->isArc();
    return skia_rs_graphite_geom_shape_convex(
            static_cast<uint8_t>(fType), simpleFill,
            isArc ? fArc.sweepAngle() : 0.f, isArc && fArc.isWedge(),
            isPath && fPath.isConvex(), isPath && fPath.isLastContourClosed());
}

Rect Shape::bounds() const {
    if (fType == Type::kPath) {
        return fPath.getBounds();
    }
    FfiRectVals rv = (fType == Type::kRect || fType == Type::kLine) ? to_ffi_rect(fRect) : FfiRectVals{};
    FfiArcData ad = (fType == Type::kArc) ? to_ffi_arc(fArc) : FfiArcData{};
    return from_ffi_rect(skia_rs_graphite_geom_shape_non_path_bounds(
            static_cast<uint8_t>(fType),
            (fType == Type::kRect || fType == Type::kLine) ? rv.v : nullptr,
            fType == Type::kRRect ? raw_rrect(&fRRect) : nullptr,
            fType == Type::kArc ? &ad : nullptr));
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

float Shape::getInflationRadius(SkPaint::Join join, float miterLimit,
                                SkPaint::Cap cap, float strokeWidth) const {
    SkASSERT(miterLimit >= 0.f && strokeWidth > 0.f);
    return skia_rs_graphite_geom_shape_get_inflation_radius(
            static_cast<uint8_t>(fType), this->isArc() && this->arc().isWedge(),
            static_cast<uint32_t>(join), miterLimit, static_cast<uint32_t>(cap), strokeWidth);
}

uint16_t Shape::keySize() const {
    const bool isPath = this->isPath();
    return skia_rs_graphite_geom_shape_key_size(
            static_cast<uint8_t>(fType), isPath && fPath.isEmpty(),
            isPath ? static_cast<size_t>(fPath.countVerbs()) : 0,
            isPath ? fPath.points().size() : 0,
            isPath ? fPath.conicWeights().size() : 0);
}

void Shape::writeKey(uint32_t* key, bool includeInverted) const {
    const uint16_t sz = this->keySize();
    SkASSERT(sz > 0);
    FfiRectVals rv = (fType == Type::kRect || fType == Type::kLine) ? to_ffi_rect(fRect) : FfiRectVals{};
    FfiArcData ad = (fType == Type::kArc) ? to_ffi_arc(fArc) : FfiArcData{};

    SkSpan<const SkPathVerb> verbs;
    SkSpan<const SkPoint> pts;
    SkSpan<const float> conics;
    uint64_t genID = 0;
    uint8_t fillType = 0;
    bool pathEmpty = true;
    if (this->isPath()) {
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
            static_cast<uint8_t>(fType), fInverted, includeInverted,
            (fType == Type::kRect || fType == Type::kLine) ? rv.v : nullptr,
            fType == Type::kRRect ? raw_rrect(&fRRect) : nullptr,
            fType == Type::kArc ? &ad : nullptr,
            fillType, pathEmpty,
            reinterpret_cast<const uint8_t*>(verbs.data()), verbs.size(),
            reinterpret_cast<const float*>(pts.data()), pts.size(),
            conics.data(), conics.size(), genID, key, sz);
    SkASSERT(written == sz);
    (void)written;
}

uint32_t Shape::stateKey(bool includeInverted) const {
    return skia_rs_graphite_geom_shape_state_key(
            static_cast<uint8_t>(fType), fInverted,
            this->isPath() ? static_cast<uint8_t>(fPath.getFillType()) : 0,
            includeInverted);
}

// ============================================================================
// 4. AnalyticBlurMask & AnalyticRRectBlurMask
// ============================================================================

namespace {

sk_sp<TextureProxy> fetch_blur_proxy(Recorder* recorder, const FfiAnalyticBlurPlan& plan) {
    switch (static_cast<AnalyticBlurMask::ShapeType>(plan.shape_type)) {
        case AnalyticBlurMask::ShapeType::kRect: {
            UniqueKey key;
            static const UniqueKey::Domain kRectDomain = UniqueKey::GenerateDomain();
            UniqueKey::Builder builder(&key, kRectDomain, 1, "BlurredRectIntegralTable");
            builder[0] = plan.table_width;
            builder.finish();
            int tw = plan.table_width;
            return recorder->priv().proxyCache()->findOrCreateCachedProxy(
                    recorder, key, &tw,
                    [](const void* ctx) { return CreateIntegralTable(*static_cast<const int*>(ctx)); });
        }
        case AnalyticBlurMask::ShapeType::kCircle: {
            UniqueKey key;
            static const UniqueKey::Domain kCircleDomain = UniqueKey::GenerateDomain();
            UniqueKey::Builder builder(&key, kCircleDomain, 2, "BlurredCircleIntegralTable");
            builder[0] = plan.circle_key_words[0];
            builder[1] = plan.circle_key_words[1];
            builder.finish();
            return recorder->priv().proxyCache()->findOrCreateCachedProxy(
                    recorder, key, &plan,
                    [](const void* ctx) {
                        constexpr int kW = 512;
                        const auto* p = static_cast<const FfiAnalyticBlurPlan*>(ctx);
                        if (p->use_half_plane_approx) {
                            return CreateHalfPlaneProfile(kW);
                        }
                        const float scale = kW / p->texture_radius;
                        return CreateCircleProfile(
                                p->quantized_dev_sigma * scale, p->quantized_radius * scale, kW);
                    });
        }
        case AnalyticBlurMask::ShapeType::kRRect: {
            SK_BEGIN_REQUIRE_DENSE
            struct DerivedParams {
                SkRRect fRRectToDraw;
                SkISize fDimensions;
                float fDevSigma;
            } params{from_ffi_rrect(plan.rrect_to_draw),
                     SkISize::Make(plan.rrect_dimensions[0], plan.rrect_dimensions[1]),
                     plan.rrect_dev_sigma};
            SK_END_REQUIRE_DENSE

            static const UniqueKey::Domain kRRectDomain = UniqueKey::GenerateDomain();
            UniqueKey key;
            static constexpr uint16_t kKeySize = sizeof(DerivedParams) / sizeof(uint32_t);
            static_assert(SkIsAlign4(sizeof(DerivedParams)));
            {
                UniqueKey::Builder builder(&key, kRRectDomain, kKeySize, "BlurredRRectNinePatch");
                SK_UNSAFE_TODO(memcpy(&builder[0], &params, sizeof(DerivedParams)));
            }
            return recorder->priv().proxyCache()->findOrCreateCachedProxy(
                    recorder, key, &params,
                    [](Recorder* r, const void* ctx) -> sk_sp<Image> {
                        const auto* p = static_cast<const DerivedParams*>(ctx);
                        auto surface = Surface::MakeScratch(
                                r, SkImageInfo::MakeA8(p->fDimensions.width(), p->fDimensions.height()),
                                "BlurredRRectNinePatch", Budgeted::kYes, Mipmapped::kNo,
                                SkBackingFit::kExact);
                        if (!surface) {
                            return nullptr;
                        }
                        SkPaint paint;
                        paint.setImageFilter(SkImageFilters::Blur(p->fDevSigma, p->fDevSigma, nullptr));
                        paint.setBlendMode(SkBlendMode::kSrc);
                        surface->getCanvas()->drawRRect(p->fRRectToDraw, paint);
                        return surface->asImage();
                    });
        }
    }
    SkUNREACHABLE;
}

}  // anonymous namespace

#define FINISH_BLUR_MASK(recorder, planExpr)                                                 \
    do {                                                                                     \
        const FfiAnalyticBlurPlan plan = (planExpr);                                         \
        if (!plan.valid) { return std::nullopt; }                                            \
        sk_sp<TextureProxy> proxy = fetch_blur_proxy((recorder), plan);                      \
        if (!proxy) { return std::nullopt; }                                                 \
        return AnalyticBlurMask(Rect::FromVals(skvx::float4::Load(plan.draw_bounds)),        \
                                SkM44::ColMajor(plan.dev_to_scaled_shape),                   \
                                static_cast<AnalyticBlurMask::ShapeType>(plan.shape_type),   \
                                Rect::FromVals(skvx::float4::Load(plan.shape_data)),         \
                                SkV2{plan.blur_data[0], plan.blur_data[1]},                  \
                                std::move(proxy));                                           \
    } while (false)

std::optional<AnalyticBlurMask> AnalyticBlurMask::Make(Recorder* recorder,
                                                       const Transform& localToDeviceTransform,
                                                       float deviceSigma,
                                                       const SkRRect& srcRRect) {
    SkMatrix localToDevice = localToDeviceTransform;
    const auto devRRect = srcRRect.transform(localToDevice);
    FINISH_BLUR_MASK(recorder, skia_rs_graphite_geom_analytic_blur_plan(
            SkMatrixPriv::M44ColMajor(localToDeviceTransform.matrix()), deviceSigma,
            raw_rrect(&srcRRect), devRRect.has_value() ? raw_rrect(&(*devRRect)) : nullptr,
            recorder->priv().caps()->shaderCaps()->fFloatIs32Bits));
}

std::optional<AnalyticBlurMask> AnalyticBlurMask::MakeRect(Recorder* recorder,
                                                           const SkMatrix& localToDevice,
                                                           float devSigma,
                                                           const SkRect& srcRect) {
    float m9[9];
    localToDevice.get9(m9);
    FINISH_BLUR_MASK(recorder, skia_rs_graphite_geom_analytic_blur_plan_rect(
            m9, devSigma, srcRect.asScalars(),
            recorder->priv().caps()->shaderCaps()->fFloatIs32Bits));
}

std::optional<AnalyticBlurMask> AnalyticBlurMask::MakeCircle(Recorder* recorder,
                                                             const SkMatrix& localToDevice,
                                                             float devSigma,
                                                             const SkRect& srcRect,
                                                             const SkRect& devRect) {
    float m9[9];
    localToDevice.get9(m9);
    FINISH_BLUR_MASK(recorder, skia_rs_graphite_geom_analytic_blur_plan_circle(
            m9, devSigma, srcRect.asScalars(), devRect.asScalars()));
}

std::optional<AnalyticBlurMask> AnalyticBlurMask::MakeRRect(Recorder* recorder,
                                                            const SkMatrix& localToDevice,
                                                            float devSigma,
                                                            const SkRRect& srcRRect,
                                                            const SkRRect& devRRect) {
    float m9[9];
    localToDevice.get9(m9);
    FINISH_BLUR_MASK(recorder, skia_rs_graphite_geom_analytic_blur_plan_rrect(
            m9, devSigma, raw_rrect(&srcRRect), raw_rrect(&devRRect)));
}
#undef FINISH_BLUR_MASK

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
                SkBitmap bmp;
                if (!bmp.tryAllocPixels(SkImageInfo::Make(256, 32, kR8_unorm_SkColorType,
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
    return skia_rs_graphite_geom_rrect_blur_is_circle(
            raw_rrect(&fRRect), fLocalSigma.x, fLocalSigma.y);
}

SkV2 AnalyticRRectBlurMask::circleParams() const {
    SkASSERT(this->isCircleBlur());
    FfiFloat2 p = skia_rs_graphite_geom_rrect_blur_circle_params(
            raw_rrect(&fRRect), fLocalSigma.x, fLocalSigma.y);
    return {p.x, p.y};
}

}  // namespace skgpu::graphite
