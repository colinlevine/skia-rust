/*
 * Safe Rust bridge for:
 *   src/effects/Sk1DPathEffect.cpp, Sk2DPathEffect.cpp, SkCornerPathEffect.cpp,
 *   SkDashPathEffect.cpp, SkDiscretePathEffect.cpp, SkTrimPathEffect.cpp
 * (Phase 1 Layer 4.3 skia-rs-effects, GN target :skia).
 */

#include "include/core/SkFlattenable.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathMeasure.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkRegion.h"
#include "include/core/SkScalar.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkTypes.h"
#include "include/effects/Sk1DPathEffect.h"
#include "include/effects/Sk2DPathEffect.h"
#include "include/effects/SkCornerPathEffect.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/effects/SkDiscretePathEffect.h"
#include "include/effects/SkTrimPathEffect.h"
#include "include/private/SkAlign.h"
#include "include/private/SkTemplates.h"
#include "src/core/SkPathEffectBase.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkWriteBuffer.h"
#include "src/effects/SkDashImpl.h"
#include "src/effects/SkTrimPE.h"
#include "src/rust_bridge/gen/skia_rs_effects.h"
#include "src/utils/SkDashPathPriv.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <utility>

using namespace skia_private;

struct CornerOutCmd {
    uint8_t verb;
    uint8_t pad[3];
    SkPoint pts[3];
    float weight;
};

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(CornerOutCmd) == 32);
static_assert(sizeof(DiscreteContourPlan) == 16);
static_assert(sizeof(TrimSpanPlan) == 20);
static_assert(static_cast<uint8_t>(SkPathVerb::kMove) == 0);
static_assert(static_cast<uint8_t>(SkPathVerb::kLine) == 1);
static_assert(static_cast<uint8_t>(SkPathVerb::kQuad) == 2);
static_assert(static_cast<uint8_t>(SkPathVerb::kConic) == 3);
static_assert(static_cast<uint8_t>(SkPathVerb::kCubic) == 4);
static_assert(static_cast<uint8_t>(SkPathVerb::kClose) == 5);

namespace {
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_as_pt_const_SkPoint_67154f
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_as_pt_const_SkPoint_67154f
inline const SkiaRsPoint* as_pt(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_as_pt_SkPoint_4b364e
#define SKIA_RS_U_SkiaRsPoint_anonymous_as_pt_SkPoint_4b364e
inline SkiaRsPoint* as_pt(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_to_pt_SkPoint_2be6dd
#define SKIA_RS_U_SkiaRsPoint_anonymous_to_pt_SkPoint_2be6dd
inline SkiaRsPoint to_pt(SkPoint p) { return std::bit_cast<SkiaRsPoint>(p); }
#endif
#ifndef SKIA_RS_U_SkPoint_anonymous_from_pt_SkiaRsPoint_0de337
#define SKIA_RS_U_SkPoint_anonymous_from_pt_SkiaRsPoint_0de337
inline SkPoint from_pt(SkiaRsPoint p) { return std::bit_cast<SkPoint>(p); }
#endif
#ifndef SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
#define SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
inline const Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline const Rect* as_rect(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#ifndef SKIA_RS_U_Rect_anonymous_as_rect_SkRect_82a732
#define SKIA_RS_U_Rect_anonymous_as_rect_SkRect_82a732
inline Rect* as_rect(SkRect* r) { return reinterpret_cast<Rect*>(r); }
#endif
#ifndef SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
#define SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
inline Rect to_rect(SkRect r) { return std::bit_cast<Rect>(r); }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_from_rect_Rect_4a3c10
#define SKIA_RS_U_SkRect_anonymous_from_rect_Rect_4a3c10
inline SkRect from_rect(Rect r) { return std::bit_cast<SkRect>(r); }
#endif
}  // namespace

// ============================================================================
// Sk1DPathEffect
// ============================================================================

#define MAX_REASONABLE_ITERATIONS 100000

class Sk1DPathEffect : public SkPathEffectBase {
protected:
    bool onFilterPath(SkPathBuilder* builder, const SkPath& src, SkStrokeRec*, const SkRect*,
                      const SkMatrix&) const override {
        SkPathMeasure meas(src, false);
        do {
            int governor = MAX_REASONABLE_ITERATIONS;
            SkScalar length = meas.getLength();
            SkScalar distance = this->begin(length);
            while (distance < length && --governor >= 0) {
                SkScalar delta = this->next(builder, distance, meas);
                if (delta <= 0) break;
                distance += delta;
            }
            if (governor < 0) return false;
        } while (meas.nextContour());
        return true;
    }
    virtual SkScalar begin(SkScalar contourLength) const = 0;
    virtual SkScalar next(SkPathBuilder* dst, SkScalar dist, SkPathMeasure&) const = 0;
private:
    bool computeFastBounds(SkRect*) const override { return false; }
};

class SkPath1DPathEffectImpl : public Sk1DPathEffect {
public:
    SkPath1DPathEffectImpl(const SkPath& path, SkScalar advance, SkScalar phase,
                           SkPath1DPathEffect::Style style)
        : fPath(path), fAdvance(advance)
        , fInitialOffset(skia_rs_path_1d_initial_offset(advance, phase)), fStyle(style) {
        SkASSERT(advance > 0 && !path.isEmpty() && fInitialOffset >= 0);
    }

    bool onFilterPath(SkPathBuilder* builder, const SkPath& src, SkStrokeRec* rec,
                      const SkRect* cullRect, const SkMatrix& ctm) const override {
        rec->setFillStyle();
        return this->INHERITED::onFilterPath(builder, src, rec, cullRect, ctm);
    }

    SkScalar begin(SkScalar) const override { return fInitialOffset; }
    SkScalar next(SkPathBuilder*, SkScalar, SkPathMeasure&) const override;

    static sk_sp<SkFlattenable> CreateProc(SkReadBuffer& buffer) {
        SkScalar advance = buffer.readScalar();
        if (auto path = buffer.readPath()) {
            SkScalar phase = buffer.readScalar();
            auto style = buffer.read32LE(SkPath1DPathEffect::kLastEnum_Style);
            if (buffer.isValid()) {
                return SkPath1DPathEffect::Make(*path, advance, phase, style);
            }
        }
        return nullptr;
    }

    void flatten(SkWriteBuffer& buffer) const override {
        buffer.writeScalar(fAdvance);
        buffer.writePath(fPath);
        buffer.writeScalar(fInitialOffset);
        buffer.writeUInt(fStyle);
    }

    Factory getFactory() const override { return CreateProc; }
    const char* getTypeName() const override { return "SkPath1DPathEffect"; }

private:
    SkPath fPath;
    SkScalar fAdvance, fInitialOffset;
    SkPath1DPathEffect::Style fStyle;
    using INHERITED = Sk1DPathEffect;
};

static bool morphpoints(SkSpan<SkPoint> dst, SkSpan<const SkPoint> src,
                        SkPathMeasure& meas, SkScalar dist) {
    SkASSERT(dst.size() >= src.size());
    for (size_t i = 0; i < src.size(); i++) {
        SkPoint pos;
        SkVector tangent;
        if (!meas.getPosTan(dist + src[i].fX, &pos, &tangent)) return false;
        dst[i] = from_pt(skia_rs_path_1d_morph_point(src[i].fX, src[i].fY, to_pt(pos), to_pt(tangent)));
    }
    return true;
}

static void morphpath(SkPathBuilder* dst, const SkPath& src, SkPathMeasure& meas, SkScalar dist) {
    SkPath::Iter iter(src, false);
    SkPoint dstP[3], scratch[3];
    while (auto rec = iter.next()) {
        SkSpan<const SkPoint> srcP = rec->fPoints;
        switch (rec->fVerb) {
            case SkPathVerb::kMove:
                if (morphpoints(dstP, srcP, meas, dist)) dst->moveTo(dstP[0]);
                break;
            case SkPathVerb::kLine:
                scratch[0] = srcP[0];
                scratch[1] = from_pt(skia_rs_path_1d_line_midpoint(to_pt(srcP[0]), to_pt(srcP[1])));
                scratch[2] = srcP[1];
                srcP = scratch;
                [[fallthrough]];
            case SkPathVerb::kQuad:
                if (morphpoints(dstP, srcP.subspan(1), meas, dist)) dst->quadTo(dstP[0], dstP[1]);
                break;
            case SkPathVerb::kConic:
                if (morphpoints(dstP, srcP.subspan(1), meas, dist))
                    dst->conicTo(dstP[0], dstP[1], rec->conicWeight());
                break;
            case SkPathVerb::kCubic:
                if (morphpoints(dstP, srcP.subspan(1), meas, dist))
                    dst->cubicTo(dstP[0], dstP[1], dstP[2]);
                break;
            case SkPathVerb::kClose:
                dst->close();
                break;
        }
    }
}

SkScalar SkPath1DPathEffectImpl::next(SkPathBuilder* builder, SkScalar distance,
                                      SkPathMeasure& meas) const {
#if defined(SK_BUILD_FOR_FUZZER)
    if (builder->countPoints() > 100000) return fAdvance;
#endif
    switch (fStyle) {
        case SkPath1DPathEffect::kTranslate_Style: {
            SkPoint pos;
            if (meas.getPosTan(distance, &pos, nullptr)) builder->addPath(fPath, pos.fX, pos.fY);
        } break;
        case SkPath1DPathEffect::kRotate_Style: {
            SkMatrix matrix;
            if (meas.getMatrix(distance, &matrix)) builder->addPath(fPath, matrix);
        } break;
        case SkPath1DPathEffect::kMorph_Style:
            morphpath(builder, fPath, meas, distance);
            break;
    }
    return fAdvance;
}

sk_sp<SkPathEffect> SkPath1DPathEffect::Make(const SkPath& path, SkScalar advance, SkScalar phase,
                                             Style style) {
    return skia_rs_path_1d_is_valid(advance, phase, path.isEmpty())
                   ? sk_sp<SkPathEffect>(new SkPath1DPathEffectImpl(path, advance, phase, style))
                   : nullptr;
}

void SkPath1DPathEffect::RegisterFlattenables() { SK_REGISTER_FLATTENABLE(SkPath1DPathEffectImpl); }

// ============================================================================
// Sk2DPathEffect
// ============================================================================

class Sk2DPathEffect : public SkPathEffectBase {
public:
    explicit Sk2DPathEffect(const SkMatrix& mat) : fMatrix(mat) {
        fMatrixIsInvertible = fMatrix.invert(&fInverse);
    }
protected:
    virtual void begin(const SkIRect&, SkPathBuilder*) const {}
    virtual void next(const SkPoint&, int, int, SkPathBuilder*) const {}
    virtual void end(SkPathBuilder*) const {}

    virtual void nextSpan(int x, int y, int ucount, SkPathBuilder* builder) const {
        if (!fMatrixIsInvertible) return;
#if defined(SK_BUILD_FOR_FUZZER)
        if (ucount > 100) return;
#endif
        const SkMatrix& mat = this->getMatrix();
        do {
            SkPoint dst = from_pt(skia_rs_path_2d_cell_location(x, y, as_mat(&mat)));
            this->next(dst, x++, y, builder);
        } while (--ucount > 0);
    }

    const SkMatrix& getMatrix() const { return fMatrix; }
    void flatten(SkWriteBuffer& buffer) const override { buffer.writeMatrix(fMatrix); }

    bool onFilterPath(SkPathBuilder* dst, const SkPath& src, SkStrokeRec*,
                      const SkRect*, const SkMatrix&) const override {
        if (!fMatrixIsInvertible) return false;
        SkPath tmp = src.makeTransform(fInverse);
        SkIRect ir = tmp.getBounds().round();
        if (!ir.isEmpty()) {
            this->begin(ir, dst);
            SkRegion rgn;
            rgn.setPath(tmp, SkRegion(ir));
            for (SkRegion::Iterator iter(rgn); !iter.done(); iter.next()) {
                const SkIRect& rect = iter.rect();
#if defined(SK_BUILD_FOR_FUZZER)
                if (rect.height() > 100) continue;
#endif
                for (int y = rect.fTop; y < rect.fBottom; ++y) {
                    this->nextSpan(rect.fLeft, y, rect.width(), dst);
                }
            }
            this->end(dst);
        }
        return true;
    }

private:
    SkMatrix fMatrix, fInverse;
    bool fMatrixIsInvertible;
    bool computeFastBounds(SkRect*) const override { return false; }
};

class SkLine2DPathEffectImpl : public Sk2DPathEffect {
public:
    SkLine2DPathEffectImpl(SkScalar width, const SkMatrix& matrix)
        : Sk2DPathEffect(matrix), fWidth(width) { SkASSERT(width >= 0); }

    bool onFilterPath(SkPathBuilder* dst, const SkPath& src, SkStrokeRec* rec,
                      const SkRect* cullRect, const SkMatrix& ctm) const override {
        if (this->INHERITED::onFilterPath(dst, src, rec, cullRect, ctm)) {
            rec->setStrokeStyle(fWidth);
            return true;
        }
        return false;
    }

    void nextSpan(int u, int v, int ucount, SkPathBuilder* dst) const override {
        SkPoint dstP[2];
        if (skia_rs_line_2d_span_endpoints(u, v, ucount, as_mat(&this->getMatrix()), as_pt(dstP))) {
            dst->moveTo(dstP[0]);
            dst->lineTo(dstP[1]);
        }
    }

    static sk_sp<SkFlattenable> CreateProc(SkReadBuffer& buffer) {
        SkMatrix matrix;
        buffer.readMatrix(&matrix);
        return SkLine2DPathEffect::Make(buffer.readScalar(), matrix);
    }

    void flatten(SkWriteBuffer& buffer) const override {
        buffer.writeMatrix(this->getMatrix());
        buffer.writeScalar(fWidth);
    }

    Factory getFactory() const override { return CreateProc; }
    const char* getTypeName() const override { return "SkLine2DPathEffect"; }

private:
    SkScalar fWidth;
    using INHERITED = Sk2DPathEffect;
};

class SkPath2DPathEffectImpl : public Sk2DPathEffect {
public:
    SkPath2DPathEffectImpl(const SkMatrix& m, const SkPath& p) : INHERITED(m), fPath(p) {}
    void next(const SkPoint& loc, int, int, SkPathBuilder* dst) const override {
        dst->addPath(fPath, loc.fX, loc.fY);
    }

    static sk_sp<SkFlattenable> CreateProc(SkReadBuffer& buffer) {
        SkMatrix matrix;
        buffer.readMatrix(&matrix);
        if (auto path = buffer.readPath()) return SkPath2DPathEffect::Make(matrix, *path);
        return nullptr;
    }

    void flatten(SkWriteBuffer& buffer) const override {
        buffer.writeMatrix(this->getMatrix());
        buffer.writePath(fPath);
    }

    Factory getFactory() const override { return CreateProc; }
    const char* getTypeName() const override { return "SkPath2DPathEffect"; }

private:
    SkPath fPath;
    using INHERITED = Sk2DPathEffect;
};

sk_sp<SkPathEffect> SkLine2DPathEffect::Make(SkScalar width, const SkMatrix& matrix) {
    return skia_rs_line_2d_is_valid(width)
                   ? sk_sp<SkPathEffect>(new SkLine2DPathEffectImpl(width, matrix))
                   : nullptr;
}
sk_sp<SkPathEffect> SkPath2DPathEffect::Make(const SkMatrix& matrix, const SkPath& path) {
    return sk_sp<SkPathEffect>(new SkPath2DPathEffectImpl(matrix, path));
}
void SkLine2DPathEffect::RegisterFlattenables() { SK_REGISTER_FLATTENABLE(SkLine2DPathEffectImpl); }
void SkPath2DPathEffect::RegisterFlattenables() { SK_REGISTER_FLATTENABLE(SkPath2DPathEffectImpl); }

// ============================================================================
// SkCornerPathEffect
// ============================================================================

class SkCornerPathEffectImpl : public SkPathEffectBase {
public:
    explicit SkCornerPathEffectImpl(SkScalar radius) : fRadius(radius) { SkASSERT(radius > 0); }

    bool onFilterPath(SkPathBuilder* dst, const SkPath& src, SkStrokeRec*, const SkRect*,
                      const SkMatrix&) const override {
        if (fRadius <= 0) return false;
        CornerPathState* state = skia_rs_corner_state_new(fRadius);
        SkPath::Iter iter(src, false);
        CornerOutCmd cmds[3];
        while (auto rec = iter.next()) {
            const bool closed = (rec->fVerb == SkPathVerb::kMove) ? iter.isClosedContour() : false;
            const float w = (rec->fVerb == SkPathVerb::kConic) ? rec->conicWeight() : 0.0f;
            size_t n = skia_rs_corner_state_process(
                    state, static_cast<uint8_t>(rec->fVerb), as_pt(rec->fPoints.data()),
                    rec->fPoints.size(), w, closed, cmds);
            for (size_t i = 0; i < n; ++i) {
                switch (static_cast<SkPathVerb>(cmds[i].verb)) {
                    case SkPathVerb::kMove: dst->moveTo(cmds[i].pts[0]); break;
                    case SkPathVerb::kLine: dst->lineTo(cmds[i].pts[0]); break;
                    case SkPathVerb::kQuad: dst->quadTo(cmds[i].pts[0], cmds[i].pts[1]); break;
                    case SkPathVerb::kConic: dst->conicTo(cmds[i].pts[0], cmds[i].pts[1], cmds[i].weight); break;
                    case SkPathVerb::kCubic: dst->cubicTo(cmds[i].pts[0], cmds[i].pts[1], cmds[i].pts[2]); break;
                    case SkPathVerb::kClose: dst->close(); break;
                }
            }
        }
        SkPoint lastCorner;
        if (skia_rs_corner_state_finish(state, as_pt(&lastCorner))) dst->lineTo(lastCorner);
        skia_rs_corner_state_free(state);
        return true;
    }

    bool computeFastBounds(SkRect*) const override { return true; }
    static sk_sp<SkFlattenable> CreateProc(SkReadBuffer& buffer) { return SkCornerPathEffect::Make(buffer.readScalar()); }
    void flatten(SkWriteBuffer& buffer) const override { buffer.writeScalar(fRadius); }
    Factory getFactory() const override { return CreateProc; }
    const char* getTypeName() const override { return "SkCornerPathEffect"; }

private:
    const SkScalar fRadius;
};

sk_sp<SkPathEffect> SkCornerPathEffect::Make(SkScalar radius) {
    return skia_rs_corner_is_valid(radius) ? sk_sp<SkPathEffect>(new SkCornerPathEffectImpl(radius)) : nullptr;
}
void SkCornerPathEffect::RegisterFlattenables() {
    SkFlattenable::Register("SkCornerPathEffect", SkCornerPathEffectImpl::CreateProc);
}

// ============================================================================
// SkDashPathEffect
// ============================================================================

SkDashImpl::SkDashImpl(SkSpan<const SkScalar> intervals, SkScalar phase)
    : fIntervals(intervals.size()), fPhase(0), fInitialDashLength(-1)
    , fIntervalLength(0), fInitialDashIndex(0) {
    SkASSERT(intervals.size() > 1 && SkIsAlign2(intervals.size()));
    memcpy(fIntervals.data(), intervals.data(), intervals.size_bytes());
    SkDashPath::CalcDashParameters(phase, fIntervals, &fInitialDashLength,
                                   &fInitialDashIndex, &fIntervalLength, &fPhase);
}

bool SkDashImpl::onFilterPath(SkPathBuilder* builder, const SkPath& src, SkStrokeRec* rec,
                              const SkRect* cullRect, const SkMatrix&) const {
    return SkDashPath::InternalFilter(builder, src, rec, cullRect, fIntervals,
                                      fInitialDashLength, fInitialDashIndex, fIntervalLength, fPhase);
}

bool SkDashImpl::onAsPoints(PointData* results, const SkPath& src, const SkStrokeRec& rec,
                            const SkMatrix& matrix, const SkRect* cullRect) const {
    SkPoint pts[2];
    if (!src.isLine(pts)) return false;
    DashPointsResult* res = skia_rs_dash_as_points(
            fIntervals.data(), fIntervals.size(), fInitialDashLength, fInitialDashIndex,
            fIntervalLength, as_pt(pts), rec.getWidth(), static_cast<int32_t>(rec.getCap()),
            SkPaint::kMiter_Join == rec.getJoin(), rec.getMiter(), as_mat(&matrix),
            as_rect(cullRect), results != nullptr);
    if (!res) return false;
    if (results) {
        const SkiaRsPoint* ptsPtr = nullptr;
        size_t ptsLen = 0;
        bool hasFirst = false, hasLast = false;
        SkRect firstRect = SkRect::MakeEmpty(), lastRect = SkRect::MakeEmpty();
        skia_rs_dash_points_extract(res, as_pt(&results->fSize), &results->fFlags,
                                    &ptsPtr, &ptsLen, &hasFirst, as_rect(&firstRect),
                                    &hasLast, as_rect(&lastRect));
        results->fNumPoints = static_cast<int>(ptsLen);
        results->fPoints.reset(results->fNumPoints);
        if (ptsLen > 0) memcpy(results->fPoints.get(), ptsPtr, ptsLen * sizeof(SkPoint));
        if (hasFirst) results->fFirst = SkPath::Rect(firstRect);
        if (hasLast) results->fLast = SkPath::Rect(lastRect);
    }
    skia_rs_dash_points_free(res);
    return true;
}

std::optional<SkPathEffectBase::DashInfo> SkDashImpl::asADash() const { return {{fIntervals, fPhase}}; }

void SkDashImpl::flatten(SkWriteBuffer& buffer) const {
    buffer.writeScalar(fPhase);
    buffer.writeScalarArray(fIntervals);
}

sk_sp<SkFlattenable> SkDashImpl::CreateProc(SkReadBuffer& buffer) {
    const SkScalar phase = buffer.readScalar();
    uint32_t count = buffer.getArrayCount();
    if (!buffer.validateCanReadN<SkScalar>(count)) return nullptr;
    AutoSTArray<32, SkScalar> intervals(count);
    return buffer.readScalarArray(intervals) ? SkDashPathEffect::Make(intervals, phase) : nullptr;
}

sk_sp<SkPathEffect> SkDashPathEffect::Make(SkSpan<const SkScalar> intervals, SkScalar phase) {
    return SkDashPath::ValidDashPath(phase, intervals)
                   ? sk_sp<SkPathEffect>(new SkDashImpl(intervals, phase))
                   : nullptr;
}

// ============================================================================
// SkDiscretePathEffect
// ============================================================================

class SkDiscretePathEffectImpl : public SkPathEffectBase {
public:
    SkDiscretePathEffectImpl(SkScalar segLength, SkScalar deviation, uint32_t seedAssist)
        : fSegLength(segLength), fPerterb(deviation), fSeedAssist(seedAssist) {
        SkASSERT(skia_rs_discrete_is_valid(segLength, deviation));
    }

    bool onFilterPath(SkPathBuilder* dst, const SkPath& src, SkStrokeRec* rec,
                      const SkRect*, const SkMatrix&) const override {
        bool doFill = rec->isFillStyle();
        SkPathMeasure meas(src, doFill);
        uint32_t rngSeed = skia_rs_discrete_rng_init(fSeedAssist, meas.getLength());
        SkPoint p;
        SkVector v;
        do {
            SkScalar length = meas.getLength();
#if defined(SK_BUILD_FOR_FUZZER)
            if (length > 1000) return false;
#endif
            DiscreteContourPlan plan =
                    skia_rs_discrete_contour_plan(fSegLength, length, doFill, meas.isClosed());
            if (plan.copy_verbatim) {
                meas.getSegment(0, length, dst, true);
            } else {
                int n = plan.n;
                SkScalar delta = plan.delta, distance = plan.initial_distance;
                if (meas.getPosTan(distance, &p, &v)) {
                    dst->moveTo(from_pt(skia_rs_discrete_perturb(
                            to_pt(p), to_pt(v), skia_rs_discrete_rng_next(&rngSeed) * fPerterb)));
                }
                while (--n >= 0) {
                    distance += delta;
                    if (meas.getPosTan(distance, &p, &v)) {
                        dst->lineTo(from_pt(skia_rs_discrete_perturb(
                                to_pt(p), to_pt(v), skia_rs_discrete_rng_next(&rngSeed) * fPerterb)));
                    }
                }
                if (meas.isClosed()) dst->close();
            }
        } while (meas.nextContour());
        return true;
    }

    bool computeFastBounds(SkRect* bounds) const override {
        if (bounds) *bounds = from_rect(skia_rs_discrete_compute_fast_bounds(to_rect(*bounds), fPerterb));
        return true;
    }

    static sk_sp<SkFlattenable> CreateProc(SkReadBuffer& buffer) {
        SkScalar segLength = buffer.readScalar(), perterb = buffer.readScalar();
        return SkDiscretePathEffect::Make(segLength, perterb, buffer.readUInt());
    }

    void flatten(SkWriteBuffer& buffer) const override {
        buffer.writeScalar(fSegLength);
        buffer.writeScalar(fPerterb);
        buffer.writeUInt(fSeedAssist);
    }

    Factory getFactory() const override { return CreateProc; }
    const char* getTypeName() const override { return "SkDiscretePathEffect"; }

private:
    const SkScalar fSegLength, fPerterb;
    const uint32_t fSeedAssist;
};

sk_sp<SkPathEffect> SkDiscretePathEffect::Make(SkScalar segLength, SkScalar deviation,
                                               uint32_t seedAssist) {
    return skia_rs_discrete_is_valid(segLength, deviation)
                   ? sk_sp<SkPathEffect>(new SkDiscretePathEffectImpl(segLength, deviation, seedAssist))
                   : nullptr;
}
void SkDiscretePathEffect::RegisterFlattenables() {
    SkFlattenable::Register("SkDiscretePathEffect", SkDiscretePathEffectImpl::CreateProc);
}

// ============================================================================
// SkTrimPathEffect
// ============================================================================

namespace {

static size_t add_segments(const SkPath& src, SkScalar start, SkScalar stop, SkPathBuilder* dst,
                           bool requires_moveto = true) {
    SkASSERT(start < stop);
    SkPathMeasure measure(src, false);
    SkScalar offset = 0;
    size_t contour_count = 1;
    do {
        const auto next_offset = offset + measure.getLength();
        if (start < next_offset) {
            measure.getSegment(start - offset, stop - offset, dst, requires_moveto);
            if (stop <= next_offset) break;
        }
        contour_count++;
        offset = next_offset;
    } while (measure.nextContour());
    return contour_count;
}

}  // namespace

SkTrimPE::SkTrimPE(SkScalar startT, SkScalar stopT, SkTrimPathEffect::Mode mode)
    : fStartT(startT), fStopT(stopT), fMode(mode) {}

bool SkTrimPE::onFilterPath(SkPathBuilder* dst, const SkPath& src, SkStrokeRec*, const SkRect*,
                            const SkMatrix&) const {
    if (fStartT >= fStopT) {
        SkASSERT(fMode == SkTrimPathEffect::Mode::kNormal);
        return true;
    }
    SkScalar len = 0;
    SkPathMeasure meas(src, false);
    do { len += meas.getLength(); } while (meas.nextContour());

    TrimSpanPlan plan = skia_rs_trim_compute_spans(len, fStartT, fStopT, static_cast<uint32_t>(fMode));
    if (!plan.is_inverted) {
        if (plan.has_first_span) add_segments(src, plan.first_start, plan.first_stop, dst);
    } else {
        bool requires_moveto = true;
        if (plan.has_first_span) {
            if (add_segments(src, plan.first_start, plan.first_stop, dst) == 1 && src.isLastContourClosed()) {
                requires_moveto = false;
            }
        }
        if (plan.has_second_span) {
            add_segments(src, plan.second_start, plan.second_stop, dst, requires_moveto);
        }
    }
    return true;
}

void SkTrimPE::flatten(SkWriteBuffer& buffer) const {
    buffer.writeScalar(fStartT);
    buffer.writeScalar(fStopT);
    buffer.writeUInt(static_cast<uint32_t>(fMode));
}

sk_sp<SkFlattenable> SkTrimPE::CreateProc(SkReadBuffer& buffer) {
    const auto start = buffer.readScalar(), stop = buffer.readScalar();
    const auto mode = buffer.readUInt();
    return SkTrimPathEffect::Make(
            start, stop, (mode & 1) ? SkTrimPathEffect::Mode::kInverted : SkTrimPathEffect::Mode::kNormal);
}

sk_sp<SkPathEffect> SkTrimPathEffect::Make(SkScalar startT, SkScalar stopT, Mode mode) {
    float pinnedStart = 0.0f, pinnedStop = 0.0f;
    return skia_rs_trim_validate_and_pin(startT, stopT, static_cast<uint32_t>(mode),
                                         &pinnedStart, &pinnedStop)
                   ? sk_sp<SkPathEffect>(new SkTrimPE(pinnedStart, pinnedStop, mode))
                   : nullptr;
}
