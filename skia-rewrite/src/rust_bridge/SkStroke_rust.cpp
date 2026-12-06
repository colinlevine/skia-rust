/*
 * Safe Rust bridge for Layer 2.2 skia-rs-path (Stroking & PathUtils):
 *   SkStroke.cpp, SkStrokeRec.cpp, SkStrokerPriv.cpp, SkPathUtils.cpp.
 */

#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkStrokeRec.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTo.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkPaintDefaults.h"
#include "src/core/SkPathEnums.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkStroke.h"
#include "src/core/SkStrokerPriv.h"
#include "src/rust_bridge/gen/skia_rs_path.h"

#include <array>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>

static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkRect) == sizeof(Rect));

// Friend of SkPathBuilder (declared in include/core/SkPathBuilder.h)
class SkPathStroker {
public:
    static FfiPathBuilder PackBuilder(const SkPathBuilder* b) {
        return FfiPathBuilder{
            reinterpret_cast<const SkiaRsPoint*>(b->fPts.data()), static_cast<size_t>(b->fPts.size()),
            reinterpret_cast<const uint8_t*>(b->fVerbs.data()), static_cast<size_t>(b->fVerbs.size()),
            b->fConicWeights.data(), static_cast<size_t>(b->fConicWeights.size()),
            static_cast<uint8_t>(b->fFillType), static_cast<uint8_t>(b->fConvexity),
            static_cast<uint8_t>(b->fSegmentMask), static_cast<uint8_t>(b->fType),
            static_cast<uint8_t>(b->fIsA.fDirection), b->fIsA.fStartIndex,
            b->fIsVolatile, 0, b->fLastMoveIndex,
        };
    }

    static void ApplyRustBuf(SkPathBuilder* dst, PathDataBuf* buf) {
        if (!buf) { return; }
        size_t npts = 0, nvbs = 0, ncns = 0;
        const SkiaRsPoint* pts = skia_rs_path_buf_points(buf, &npts);
        const uint8_t* vbs = skia_rs_path_buf_verbs(buf, &nvbs);
        const float* cns = skia_rs_path_buf_conics(buf, &ncns);
        auto meta = skia_rs_path_buf_meta(buf);

        dst->fPts.clear();
        if (npts > 0) { memcpy(dst->fPts.push_back_n(npts), pts, npts * sizeof(SkPoint)); }
        dst->fVerbs.clear();
        if (nvbs > 0) { memcpy(dst->fVerbs.push_back_n(nvbs), vbs, nvbs * sizeof(SkPathVerb)); }
        dst->fConicWeights.clear();
        if (ncns > 0) { memcpy(dst->fConicWeights.push_back_n(ncns), cns, ncns * sizeof(float)); }
        dst->fFillType = static_cast<SkPathFillType>(meta.fill_type);
        dst->fIsVolatile = meta.is_volatile;
        dst->fConvexity = static_cast<SkPathConvexity>(meta.convexity);
        dst->fSegmentMask = meta.segment_mask;
        dst->fLastMoveIndex = meta.last_move_index;
        dst->fType = static_cast<SkPathIsAType>(meta.is_a_type);
        dst->fIsA.fDirection = static_cast<SkPathDirection>(meta.is_a_dir);
        dst->fIsA.fStartIndex = meta.is_a_start_index;
        skia_rs_path_buf_free(buf);
    }

    static void RunCap(SkPaint::Cap cap, SkPathBuilder* sink,
                       const SkPoint& pivot, const SkVector& normal,
                       const SkPoint& stop, bool extendLastPt) {
        FfiPathBuilder in = PackBuilder(sink);
        ApplyRustBuf(sink, skia_rs_stroker_apply_cap(
                static_cast<uint8_t>(cap), &in, std::bit_cast<SkiaRsPoint>(pivot),
                std::bit_cast<SkiaRsPoint>(normal), std::bit_cast<SkiaRsPoint>(stop), extendLastPt));
    }

    static void RunJoin(SkPaint::Join join, SkPathBuilder* outer, SkPathBuilder* inner,
                        const SkVector& beforeUnitNormal, const SkPoint& pivot,
                        const SkVector& afterUnitNormal, SkScalar radius,
                        SkScalar invMiterLimit, bool prevIsLine, bool currIsLine) {
        FfiPathBuilder outerIn = PackBuilder(outer), innerIn = PackBuilder(inner);
        PathDataBuf *outOuter = nullptr, *outInner = nullptr;
        skia_rs_stroker_apply_join(
                static_cast<uint8_t>(join), &outerIn, &innerIn,
                std::bit_cast<SkiaRsPoint>(beforeUnitNormal), std::bit_cast<SkiaRsPoint>(pivot),
                std::bit_cast<SkiaRsPoint>(afterUnitNormal), radius, invMiterLimit,
                prevIsLine, currIsLine, &outOuter, &outInner);
        ApplyRustBuf(outer, outOuter);
        ApplyRustBuf(inner, outInner);
    }
};

// ============================================================================
// SkStrokerPriv.cpp
// ============================================================================

static void ButtCapper(SkPathBuilder* sink, const SkPoint& pivot, const SkVector& normal,
                       const SkPoint& stop, bool extendLastPt) {
    SkPathStroker::RunCap(SkPaint::kButt_Cap, sink, pivot, normal, stop, extendLastPt);
}

static void RoundCapper(SkPathBuilder* sink, const SkPoint& pivot, const SkVector& normal,
                        const SkPoint& stop, bool extendLastPt) {
    SkPathStroker::RunCap(SkPaint::kRound_Cap, sink, pivot, normal, stop, extendLastPt);
}

static void SquareCapper(SkPathBuilder* sink, const SkPoint& pivot, const SkVector& normal,
                         const SkPoint& stop, bool extendLastPt) {
    SkPathStroker::RunCap(SkPaint::kSquare_Cap, sink, pivot, normal, stop, extendLastPt);
}

static void MiterJoiner(SkPathBuilder* outer, SkPathBuilder* inner,
                        const SkVector& beforeUnitNormal, const SkPoint& pivot,
                        const SkVector& afterUnitNormal, SkScalar radius,
                        SkScalar invMiterLimit, bool prevIsLine, bool currIsLine) {
    SkPathStroker::RunJoin(SkPaint::kMiter_Join, outer, inner, beforeUnitNormal, pivot,
                           afterUnitNormal, radius, invMiterLimit, prevIsLine, currIsLine);
}

static void RoundJoiner(SkPathBuilder* outer, SkPathBuilder* inner,
                        const SkVector& beforeUnitNormal, const SkPoint& pivot,
                        const SkVector& afterUnitNormal, SkScalar radius,
                        SkScalar invMiterLimit, bool prevIsLine, bool currIsLine) {
    SkPathStroker::RunJoin(SkPaint::kRound_Join, outer, inner, beforeUnitNormal, pivot,
                           afterUnitNormal, radius, invMiterLimit, prevIsLine, currIsLine);
}

static void BluntJoiner(SkPathBuilder* outer, SkPathBuilder* inner,
                        const SkVector& beforeUnitNormal, const SkPoint& pivot,
                        const SkVector& afterUnitNormal, SkScalar radius,
                        SkScalar invMiterLimit, bool prevIsLine, bool currIsLine) {
    SkPathStroker::RunJoin(SkPaint::kBevel_Join, outer, inner, beforeUnitNormal, pivot,
                           afterUnitNormal, radius, invMiterLimit, prevIsLine, currIsLine);
}

SkStrokerPriv::CapProc SkStrokerPriv::CapFactory(SkPaint::Cap cap) {
    static constexpr auto gCappers = std::to_array<SkStrokerPriv::CapProc>({
        ButtCapper, RoundCapper, SquareCapper
    });
    SkASSERT((unsigned)cap < SkPaint::kCapCount);
    return gCappers[cap];
}

SkStrokerPriv::JoinProc SkStrokerPriv::JoinFactory(SkPaint::Join join) {
    static constexpr auto gJoiners = std::to_array<SkStrokerPriv::JoinProc>({
        MiterJoiner, RoundJoiner, BluntJoiner
    });
    SkASSERT((unsigned)join < SkPaint::kJoinCount);
    return gJoiners[join];
}

// ============================================================================
// SkStroke.cpp
// ============================================================================

SkStroke::SkStroke() {
    fWidth = SK_Scalar1;
    fMiterLimit = SkPaintDefaults_MiterLimit;
    fResScale = 1;
    fCap = SkPaint::kDefault_Cap;
    fJoin = SkPaint::kDefault_Join;
    fDoFill = false;
}

SkStroke::SkStroke(const SkPaint& p) {
    fWidth = p.getStrokeWidth();
    fMiterLimit = p.getStrokeMiter();
    fResScale = 1;
    fCap = (uint8_t)p.getStrokeCap();
    fJoin = (uint8_t)p.getStrokeJoin();
    fDoFill = SkToU8(p.getStyle() == SkPaint::kStrokeAndFill_Style);
}

SkStroke::SkStroke(const SkPaint& p, SkScalar width) {
    fWidth = width;
    fMiterLimit = p.getStrokeMiter();
    fResScale = 1;
    fCap = (uint8_t)p.getStrokeCap();
    fJoin = (uint8_t)p.getStrokeJoin();
    fDoFill = SkToU8(p.getStyle() == SkPaint::kStrokeAndFill_Style);
}

void SkStroke::setWidth(SkScalar width) {
    SkASSERT(width >= 0);
    fWidth = width;
}

void SkStroke::setMiterLimit(SkScalar miterLimit) {
    SkASSERT(miterLimit >= 0);
    fMiterLimit = miterLimit;
}

void SkStroke::setCap(SkPaint::Cap cap) {
    SkASSERT((unsigned)cap < SkPaint::kCapCount);
    fCap = SkToU8(cap);
}

void SkStroke::setJoin(SkPaint::Join join) {
    SkASSERT((unsigned)join < SkPaint::kJoinCount);
    fJoin = SkToU8(join);
}

void SkStroke::strokePath(const SkPath& src, SkPathBuilder* dst) const {
    SkASSERT(dst);
    float radius = fWidth / 2.f;
    if (radius <= 0) {
        return;
    }
    const auto raw = SkPathPriv::Raw(src, SkResolveConvexity::kNo);
    if (!raw) {
        return;
    }
    FfiPathRaw rawIn{
        reinterpret_cast<const SkiaRsPoint*>(raw->fPoints.data()), raw->fPoints.size(),
        reinterpret_cast<const uint8_t*>(raw->fVerbs.data()), raw->fVerbs.size(),
        raw->fConics.data(), raw->fConics.size(),
        std::bit_cast<Rect>(raw->fBounds), static_cast<uint8_t>(raw->fFillType),
        static_cast<uint8_t>(raw->fConvexity), raw->fSegmentMask, 0,
    };
    SkPathStroker::ApplyRustBuf(dst, skia_rs_stroke_path(
            fWidth, fMiterLimit, fResScale, fCap, fJoin, fDoFill, &rawIn));
}

void SkStroke::strokeRect(const SkRect& origRect, SkPathBuilder* dst, SkPathDirection dir) const {
    SkASSERT(dst != nullptr);
    SkPathStroker::ApplyRustBuf(dst, skia_rs_stroke_rect(
            fWidth, fMiterLimit, fResScale, fCap, fJoin, fDoFill,
            std::bit_cast<Rect>(origRect), static_cast<uint8_t>(dir)));
}

// ============================================================================
// SkStrokeRec.cpp
// ============================================================================

#define kStrokeRec_FillStyleWidth (-SK_Scalar1)

SkStrokeRec::SkStrokeRec(InitStyle s) {
    fResScale = 1;
    fWidth = (kFill_InitStyle == s) ? kStrokeRec_FillStyleWidth : 0;
    fMiterLimit = SkPaintDefaults_MiterLimit;
    fCap = SkPaint::kDefault_Cap;
    fJoin = SkPaint::kDefault_Join;
    fStrokeAndFill = false;
}

SkStrokeRec::SkStrokeRec(const SkPaint& paint, SkScalar resScale) {
    this->init(paint, paint.getStyle(), resScale);
}

SkStrokeRec::SkStrokeRec(const SkPaint& paint, SkPaint::Style styleOverride, SkScalar resScale) {
    this->init(paint, styleOverride, resScale);
}

void SkStrokeRec::init(const SkPaint& paint, SkPaint::Style style, SkScalar resScale) {
    fResScale = resScale;
    switch (style) {
        case SkPaint::kFill_Style:
            fWidth = kStrokeRec_FillStyleWidth;
            fStrokeAndFill = false;
            break;
        case SkPaint::kStroke_Style:
            fWidth = paint.getStrokeWidth();
            fStrokeAndFill = false;
            break;
        case SkPaint::kStrokeAndFill_Style:
            if (0 == paint.getStrokeWidth()) {
                fWidth = kStrokeRec_FillStyleWidth;
                fStrokeAndFill = false;
            } else {
                fWidth = paint.getStrokeWidth();
                fStrokeAndFill = true;
            }
            break;
        default:
            fWidth = kStrokeRec_FillStyleWidth;
            fStrokeAndFill = false;
            break;
    }
    fMiterLimit = paint.getStrokeMiter();
    fCap = paint.getStrokeCap();
    fJoin = paint.getStrokeJoin();
}

SkStrokeRec::Style SkStrokeRec::getStyle() const {
    if (fWidth < 0) {
        return kFill_Style;
    } else if (0 == fWidth) {
        return kHairline_Style;
    } else {
        return fStrokeAndFill ? kStrokeAndFill_Style : kStroke_Style;
    }
}

void SkStrokeRec::setFillStyle() {
    fWidth = kStrokeRec_FillStyleWidth;
    fStrokeAndFill = false;
}

void SkStrokeRec::setHairlineStyle() {
    fWidth = 0;
    fStrokeAndFill = false;
}

void SkStrokeRec::setStrokeStyle(SkScalar width, bool strokeAndFill) {
    if (strokeAndFill && (0 == width)) {
        this->setFillStyle();
    } else {
        fWidth = width;
        fStrokeAndFill = strokeAndFill;
    }
}

#ifdef SK_DEBUG
bool gDebugStrokerErrorSet = false;
SkScalar gDebugStrokerError;
#endif

bool SkStrokeRec::applyToPath(SkPathBuilder* dst, const SkPath& src) const {
    if (fWidth <= 0) {
        return false;
    }
    SkStroke stroker;
    stroker.setCap((SkPaint::Cap)fCap);
    stroker.setJoin((SkPaint::Join)fJoin);
    stroker.setMiterLimit(fMiterLimit);
    stroker.setWidth(fWidth);
    stroker.setDoFill(fStrokeAndFill);
#ifdef SK_DEBUG
    stroker.setResScale(gDebugStrokerErrorSet ? gDebugStrokerError : fResScale);
#else
    stroker.setResScale(fResScale);
#endif
    stroker.strokePath(src, dst);
    return true;
}

void SkStrokeRec::applyToPaint(SkPaint* paint) const {
    if (fWidth < 0) {
        paint->setStyle(SkPaint::kFill_Style);
        return;
    }
    paint->setStyle(fStrokeAndFill ? SkPaint::kStrokeAndFill_Style : SkPaint::kStroke_Style);
    paint->setStrokeWidth(fWidth);
    paint->setStrokeMiter(fMiterLimit);
    paint->setStrokeCap((SkPaint::Cap)fCap);
    paint->setStrokeJoin((SkPaint::Join)fJoin);
}

SkScalar SkStrokeRec::getInflationRadius() const {
    return GetInflationRadius((SkPaint::Join)fJoin, fMiterLimit, (SkPaint::Cap)fCap, fWidth);
}

SkScalar SkStrokeRec::GetInflationRadius(const SkPaint& paint, SkPaint::Style style) {
    SkScalar width = SkPaint::kFill_Style == style ? -SK_Scalar1 : paint.getStrokeWidth();
    return GetInflationRadius(paint.getStrokeJoin(), paint.getStrokeMiter(), paint.getStrokeCap(),
                              width);
}

SkScalar SkStrokeRec::GetInflationRadius(SkPaint::Join join, SkScalar miterLimit,
                                         SkPaint::Cap cap, SkScalar strokeWidth) {
    return skia_rs_stroke_rec_inflation_radius(
            static_cast<uint8_t>(join), miterLimit, static_cast<uint8_t>(cap), strokeWidth);
}

// ============================================================================
// SkPathUtils.cpp
// ============================================================================

namespace skpathutils {

bool FillPathWithPaint(const SkPath& origSrc, const SkPaint& paint, SkPathBuilder* builder,
                       const SkRect* cullRect, const SkMatrix& ctm) {
    if (!origSrc.isFinite()) {
        builder->reset();
        return false;
    }

    const SkScalar resScale = SkMatrixPriv::ComputeResScaleForStroking(ctm);
    SkStrokeRec rec(paint, resScale);

#if defined(SK_BUILD_FOR_FUZZER)
    if (rec.getStyle() == SkStrokeRec::Style::kStroke_Style && rec.getWidth() < 0.001) {
        return false;
    }
    if (rec.needToApply()) {
        const SkRect& bounds = origSrc.getBounds();
        if (bounds.width() > 1e9f || bounds.height() > 1e9f) {
            return false;
        }
    }
#endif

    const SkPath* srcPtr = &origSrc;
    SkPath pathStorage;
    SkPathEffect* pe = paint.getPathEffect();
    if (pe && pe->filterPath(builder, origSrc, &rec, cullRect, ctm)) {
        pathStorage = builder->detach();
        srcPtr = &pathStorage;
    }
    if (!rec.applyToPath(builder, *srcPtr)) {
        *builder = *srcPtr;
    }

    if (!builder->isFinite()) {
        builder->reset();
    }
    return !rec.isHairlineStyle();
}

bool FillPathWithPaint(const SkPath& src, const SkPaint& paint, SkPathBuilder* dst) {
    return FillPathWithPaint(src, paint, dst, nullptr, SkMatrix::I());
}

SkPath FillPathWithPaint(const SkPath& src, const SkPaint& paint, bool* isFillPtr) {
    SkPathBuilder builder;
    bool isFill = FillPathWithPaint(src, paint, &builder);
    if (isFillPtr) {
        *isFillPtr = isFill;
    }
    return builder.detach();
}

}  // namespace skpathutils
