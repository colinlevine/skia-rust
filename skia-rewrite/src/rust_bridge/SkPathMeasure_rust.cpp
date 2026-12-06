/*
 * Safe Rust bridge for Layer 2.2 skia-rs-path (Path Measurement):
 *   SkContourMeasure.cpp, SkPathMeasure.cpp.
 */

#include "include/core/SkContourMeasure.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathMeasure.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTo.h"
#include "src/core/SkPathMeasurePriv.h"
#include "src/core/SkPathPriv.h"
#include "src/rust_bridge/gen/skia_rs_path.h"

#include <array>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <utility>

struct ContourSegment {
    float distance;
    uint32_t pt_index;
    uint32_t t_value_and_type;
};

static_assert(sizeof(ContourSegment) == 12);
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));

namespace {

#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
inline SkiaRsPoint* rs(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
inline const SkiaRsPoint* rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif

FfiPathBuilder make_seed_builder(const SkPathBuilder* dst, bool seeded,
                                 const SkPoint* seedPt, const uint8_t* seedVerb) {
    return FfiPathBuilder{
        seeded ? rs(seedPt) : nullptr, seeded ? 1u : 0u,
        seeded ? seedVerb : nullptr, seeded ? 1u : 0u,
        nullptr, 0u,
        static_cast<uint8_t>(dst->fillType()), static_cast<uint8_t>(SkPathConvexity::kUnknown),
        0, 0, 0, 0, false, 0, seeded ? 0 : -1,
    };
}

void replay_rust_buf_verbs(SkPathBuilder* dst, PathDataBuf* buf, size_t skipVerbs) {
    if (!buf) { return; }
    size_t npts = 0, nvbs = 0, ncns = 0;
    const SkPoint* pts = reinterpret_cast<const SkPoint*>(skia_rs_path_buf_points(buf, &npts));
    const uint8_t* vbs = skia_rs_path_buf_verbs(buf, &nvbs);
    const float* cns = skia_rs_path_buf_conics(buf, &ncns);

    size_t pi = 0, ci = 0;
    for (size_t vi = 0; vi < nvbs; ++vi) {
        bool emit = (vi >= skipVerbs);
        switch (static_cast<SkPathVerb>(vbs[vi])) {
            case SkPathVerb::kMove:  if (emit) { dst->moveTo(pts[pi]); } pi += 1; break;
            case SkPathVerb::kLine:  if (emit) { dst->lineTo(pts[pi]); } pi += 1; break;
            case SkPathVerb::kQuad:  if (emit) { dst->quadTo(pts[pi], pts[pi + 1]); } pi += 2; break;
            case SkPathVerb::kConic: if (emit) { dst->conicTo(pts[pi], pts[pi + 1], cns[ci]); } pi += 2; ci += 1; break;
            case SkPathVerb::kCubic: if (emit) { dst->cubicTo(pts[pi], pts[pi + 1], pts[pi + 2]); } pi += 3; break;
            case SkPathVerb::kClose: if (emit) { dst->close(); } break;
        }
    }
    skia_rs_path_buf_free(buf);
}

}  // namespace

// ============================================================================
// SkContourMeasure.cpp
// ============================================================================

SkScalar SkContourMeasure::Segment::getScalarT() const {
    static_assert(sizeof(SkContourMeasure::Segment) == sizeof(ContourSegment));
    return skia_rs_contour_t_value_to_scalar(fTValue);
}

void SkContourMeasure_segTo(const SkPoint pts[], unsigned segType,
                            SkScalar startT, SkScalar stopT, SkPathBuilder* dst) {
    size_t ptCount = (segType == kLine_SegType) ? 2 : (segType == kQuad_SegType) ? 3 : 4;
    bool seeded = !dst->isEmpty();
    SkPoint seedPt = seeded ? dst->getLastPt().value_or(SkPoint{0, 0}) : SkPoint{0, 0};
    uint8_t seedVerb = static_cast<uint8_t>(SkPathVerb::kMove);
    FfiPathBuilder dstIn = make_seed_builder(dst, seeded, &seedPt, &seedVerb);
    auto* buf = skia_rs_contour_seg_to(rs(pts), ptCount, static_cast<uint8_t>(segType),
                                       startT, stopT, &dstIn);
    replay_rust_buf_verbs(dst, buf, seeded ? 1 : 0);
}

class SkContourMeasureIter::Impl {
public:
    Impl(const SkPath& path, bool forceClosed, SkScalar resScale) {
        auto pts = path.points();
        auto vbs = path.verbs();
        auto cns = path.conicWeights();
        fIter = skia_rs_contour_iter_new(
                rs(pts.data()), pts.size(),
                reinterpret_cast<const uint8_t*>(vbs.data()), vbs.size(),
                cns.data(), cns.size(), forceClosed, resScale);
    }

    ~Impl() { skia_rs_contour_iter_free(fIter); }
    bool hasNextSegments() const { return skia_rs_contour_iter_has_next(fIter); }

    SkContourMeasure* buildSegments() {
        ContourMeasure* cm = skia_rs_contour_iter_next(fIter);
        if (!cm) { return nullptr; }
        size_t nsegs = 0, npts = 0;
        const ContourSegment* rawSegs = skia_rs_contour_measure_segments(cm, &nsegs);
        const SkPoint* rawPts = reinterpret_cast<const SkPoint*>(skia_rs_contour_measure_pts(cm, &npts));
        SkScalar length = skia_rs_contour_measure_length(cm);
        bool isClosed = skia_rs_contour_measure_is_closed(cm);

        SkTDArray<SkContourMeasure::Segment> segs;
        if (nsegs > 0) {
            segs.resize(nsegs);
            for (size_t i = 0; i < nsegs; ++i) {
                segs[i].fDistance = rawSegs[i].distance;
                segs[i].fPtIndex = rawSegs[i].pt_index;
                segs[i].fTValue = rawSegs[i].t_value_and_type & 0x3FFFFFFFu;
                segs[i].fType = (rawSegs[i].t_value_and_type >> 30) & 0x3u;
            }
        }
        SkTDArray<SkPoint> pts;
        if (npts > 0) { pts.append(npts, rawPts); }
        skia_rs_contour_measure_free(cm);
        return new SkContourMeasure(std::move(segs), std::move(pts), length, isClosed);
    }

private:
    ContourMeasureIter* fIter = nullptr;
};

SkContourMeasureIter::SkContourMeasureIter() {}

SkContourMeasureIter::SkContourMeasureIter(const SkPath& path, bool forceClosed,
                                           SkScalar resScale) {
    this->reset(path, forceClosed, resScale);
}

SkContourMeasureIter::~SkContourMeasureIter() {}

SkContourMeasureIter::SkContourMeasureIter(SkContourMeasureIter&&) = default;
SkContourMeasureIter& SkContourMeasureIter::operator=(SkContourMeasureIter&&) = default;

void SkContourMeasureIter::reset(const SkPath& path, bool forceClosed, SkScalar resScale) {
    if (path.isFinite()) {
        fImpl = std::make_unique<Impl>(path, forceClosed, resScale);
    } else {
        fImpl.reset();
    }
}

sk_sp<SkContourMeasure> SkContourMeasureIter::next() {
    if (!fImpl) {
        return nullptr;
    }
    while (fImpl->hasNextSegments()) {
        if (auto* cm = fImpl->buildSegments()) {
            return sk_sp<SkContourMeasure>(cm);
        }
    }
    return nullptr;
}

SkContourMeasure::SkContourMeasure(SkTDArray<Segment>&& segs, SkTDArray<SkPoint>&& pts,
                                   SkScalar length, bool isClosed)
    : fSegments(std::move(segs))
    , fPts(std::move(pts))
    , fLength(length)
    , fIsClosed(isClosed) {}

const SkContourMeasure::Segment* SkContourMeasure::distanceToSegment(
        SkScalar distance, SkScalar* t) const {
    const Segment* seg = fSegments.begin();
    int count = fSegments.size();
    unsigned lo = 0;
    unsigned hi = count - 1;
    while (lo < hi) {
        unsigned mid = (hi + lo) >> 1;
        if (seg[mid].fDistance < distance) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    int index = static_cast<int>(hi);
    if (seg[hi].fDistance < distance && index + 1 < count) {
        index += 1;
    }
    seg = &seg[index];

    SkScalar startT = 0, startD = 0;
    if (index > 0) {
        startD = seg[-1].fDistance;
        if (seg[-1].fPtIndex == seg->fPtIndex) {
            startT = seg[-1].getScalarT();
        }
    }
    *t = startT + (seg->getScalarT() - startT) * (distance - startD) / (seg->fDistance - startD);
    return seg;
}

bool SkContourMeasure::getPosTan(SkScalar distance, SkPoint* pos, SkVector* tangent) const {
    static_assert(sizeof(Segment) == sizeof(ContourSegment));
    static_assert(std::bit_cast<std::array<uint32_t, 3>>(Segment{0.0f, 0u, 1u, 2u})[2] ==
                  (1u | (2u << 30)));
    return skia_rs_contour_get_pos_tan(
            reinterpret_cast<const ContourSegment*>(fSegments.begin()),
            static_cast<size_t>(fSegments.size()),
            rs(fPts.begin()), static_cast<size_t>(fPts.size()),
            fLength, distance, rs(pos), rs(tangent));
}

bool SkContourMeasure::getMatrix(SkScalar distance, SkMatrix* matrix, MatrixFlags flags) const {
    return skia_rs_contour_get_matrix(
            reinterpret_cast<const ContourSegment*>(fSegments.begin()),
            static_cast<size_t>(fSegments.size()),
            rs(fPts.begin()), static_cast<size_t>(fPts.size()),
            fLength, distance, static_cast<uint32_t>(flags), reinterpret_cast<Matrix*>(matrix));
}

bool SkContourMeasure::getSegment(SkScalar startD, SkScalar stopD, SkPathBuilder* dst,
                                  bool startWithMoveTo) const {
    SkASSERT(dst);
    bool seeded = !startWithMoveTo && !dst->isEmpty();
    SkPoint seedPt = seeded ? dst->getLastPt().value_or(SkPoint{0, 0}) : SkPoint{0, 0};
    uint8_t seedVerb = static_cast<uint8_t>(SkPathVerb::kMove);
    FfiPathBuilder dstIn = make_seed_builder(dst, seeded, &seedPt, &seedVerb);
    auto* buf = skia_rs_contour_get_segment(
            reinterpret_cast<const ContourSegment*>(fSegments.begin()),
            static_cast<size_t>(fSegments.size()),
            rs(fPts.begin()), static_cast<size_t>(fPts.size()),
            fLength, startD, stopD, startWithMoveTo, &dstIn);
    if (!buf) { return false; }
    replay_rust_buf_verbs(dst, buf, seeded ? 1 : 0);
    return true;
}

SkContourMeasure::VerbMeasure SkContourMeasure::ForwardVerbIterator::operator*() const {
    static constexpr auto seg_pt_count = std::to_array<size_t>({2, 3, 4, 4});
    static constexpr auto seg_verb = std::to_array<SkPathVerb>({
        SkPathVerb::kLine,
        SkPathVerb::kQuad,
        SkPathVerb::kCubic,
        SkPathVerb::kConic,
    });
    return {
        fSegments.front().fDistance,
        seg_verb[fSegments.front().fType],
        SkSpan(fPts.data() + fSegments.front().fPtIndex, seg_pt_count[fSegments.front().fType]),
    };
}

// ============================================================================
// SkPathMeasure.cpp
// ============================================================================

SkPathMeasure::SkPathMeasure() {}

SkPathMeasure::SkPathMeasure(const SkPath& path, bool forceClosed, SkScalar resScale)
    : fIter(path, forceClosed, resScale) {
    fContour = fIter.next();
}

SkPathMeasure::~SkPathMeasure() {}

void SkPathMeasure::setPath(const SkPath* path, bool forceClosed) {
    fIter.reset(path ? *path : SkPath(), forceClosed);
    fContour = fIter.next();
}

SkScalar SkPathMeasure::getLength() {
    return fContour ? fContour->length() : 0;
}

bool SkPathMeasure::getPosTan(SkScalar distance, SkPoint* position, SkVector* tangent) {
    return fContour && fContour->getPosTan(distance, position, tangent);
}

bool SkPathMeasure::getMatrix(SkScalar distance, SkMatrix* matrix, MatrixFlags flags) {
    return fContour && fContour->getMatrix(distance, matrix,
                                           static_cast<SkContourMeasure::MatrixFlags>(flags));
}

bool SkPathMeasure::getSegment(SkScalar startD, SkScalar stopD, SkPathBuilder* dst,
                               bool startWithMoveTo) {
    return fContour && fContour->getSegment(startD, stopD, dst, startWithMoveTo);
}

bool SkPathMeasure::isClosed() {
    return fContour && fContour->isClosed();
}

bool SkPathMeasure::nextContour() {
    fContour = fIter.next();
    return !!fContour;
}

#ifdef SK_DEBUG
void SkPathMeasure::dump() {}
#endif

size_t SkPathMeasurePriv::CountSegments(const SkPathMeasure& meas) {
    if (auto cntr = meas.currentMeasure()) {
        return cntr->fSegments.size();
    }
    return 0;
}
