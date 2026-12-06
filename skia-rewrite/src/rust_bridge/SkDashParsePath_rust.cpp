/*
 * Safe Rust bridge for Layer 2.2 skia-rs-path (Utils — :skia / skia_utils_private):
 *   src/utils/SkDashPath.cpp, src/utils/SkParsePath.cpp.
 */

#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkTypes.h"
#include "include/utils/SkParsePath.h"
#include "src/core/SkPathEffectBase.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkPathRaw.h"
#include "src/rust_bridge/gen/skia_rs_path.h"
#include "src/utils/SkDashPathPriv.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>

static_assert(sizeof(FfiStrokeRec) == 16);
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkRect) == sizeof(Rect));

namespace {

void replace_builder_from_rust_buf(SkPathBuilder* dst, PathDataBuf* buf) {
    if (!buf) { return; }
    size_t npts = 0, nvbs = 0, ncns = 0;
    const SkPoint* pts = reinterpret_cast<const SkPoint*>(skia_rs_path_buf_points(buf, &npts));
    const uint8_t* vbs = skia_rs_path_buf_verbs(buf, &nvbs);
    const float* cns = skia_rs_path_buf_conics(buf, &ncns);
    auto meta = skia_rs_path_buf_meta(buf);

    dst->reset();
    dst->setFillType(static_cast<SkPathFillType>(meta.fill_type));
    dst->setIsVolatile(meta.is_volatile);
    if (nvbs > 0) {
        SkPathRaw raw{
            {pts, npts}, {reinterpret_cast<const SkPathVerb*>(vbs), nvbs}, {cns, ncns},
            SkRect::MakeEmpty(), static_cast<SkPathFillType>(meta.fill_type),
            static_cast<SkPathConvexity>(meta.convexity), meta.segment_mask,
        };
        dst->addRaw(raw, SkPathBuilder::Reserve::kGrow);
    }
    skia_rs_path_buf_free(buf);
}

}  // namespace

void SkDashPath::CalcDashParameters(SkScalar phase, SkSpan<const SkScalar> intervals,
                                    SkScalar* initialDashLength, size_t* initialDashIndex,
                                    SkScalar* intervalLength, SkScalar* adjustedPhase) {
    skia_rs_dash_calc_parameters(phase, intervals.data(), intervals.size(),
            initialDashLength, initialDashIndex, intervalLength, adjustedPhase);
}

bool SkDashPath::InternalFilter(SkPathBuilder* dst, const SkPath& src, SkStrokeRec* rec,
                                const SkRect* cullRect, SkSpan<const SkScalar> aIntervals,
                                SkScalar initialDashLength, int32_t initialDashIndex,
                                SkScalar intervalLength, SkScalar startPhase,
                                StrokeRecApplication strokeRecApplication) {
    if (src.points().empty()) { return true; }
    auto srcRawOpt = SkPathPriv::Raw(src, SkResolveConvexity::kNo);
    if (!srcRawOpt) { return false; }
    const SkPathRaw& raw = *srcRawOpt;

    FfiStrokeRec ioRec{
        rec->getResScale(), rec->getWidth(), rec->getMiter(),
        static_cast<uint8_t>(rec->getCap()), static_cast<uint8_t>(rec->getJoin()),
        rec->getStyle() == SkStrokeRec::kStrokeAndFill_Style, 0,
    };

    auto dstPts = dst->points();
    auto dstVbs = dst->verbs();
    auto dstCns = dst->conicWeights();
    FfiPathBuilder dstIn{
        reinterpret_cast<const SkiaRsPoint*>(dstPts.data()), dstPts.size(),
        reinterpret_cast<const uint8_t*>(dstVbs.data()), dstVbs.size(),
        dstCns.data(), dstCns.size(),
        static_cast<uint8_t>(dst->fillType()), static_cast<uint8_t>(SkPathConvexity::kUnknown),
        SkPathPriv::ComputeSegmentMask(dstVbs), 0, 0, 0, false, 0,
        dstVbs.empty() ? -1 : SkPathPriv::FindLastMoveToIndex(dstVbs, dstPts.size()),
    };
    FfiPathRaw srcIn{
        reinterpret_cast<const SkiaRsPoint*>(raw.fPoints.data()), raw.fPoints.size(),
        reinterpret_cast<const uint8_t*>(raw.fVerbs.data()), raw.fVerbs.size(),
        raw.fConics.data(), raw.fConics.size(),
        std::bit_cast<Rect>(raw.fBounds), static_cast<uint8_t>(raw.fFillType),
        static_cast<uint8_t>(raw.fConvexity), raw.fSegmentMask, 0,
    };

    bool ok = false;
    auto* buf = skia_rs_dash_internal_filter(
            &dstIn, &srcIn, &ioRec, reinterpret_cast<const Rect*>(cullRect),
            aIntervals.data(), aIntervals.size(), initialDashLength, initialDashIndex,
            intervalLength, startPhase, strokeRecApplication == StrokeRecApplication::kAllow, &ok);

    if (ioRec.width < 0) { rec->setFillStyle(); }
    else if (ioRec.width == 0) { rec->setHairlineStyle(); }
    else { rec->setStrokeStyle(ioRec.width, ioRec.stroke_and_fill); }
    rec->setStrokeParams(static_cast<SkPaint::Cap>(ioRec.cap),
                         static_cast<SkPaint::Join>(ioRec.join), ioRec.miter_limit);

    replace_builder_from_rust_buf(dst, buf);
    return ok;
}

bool SkDashPath::FilterDashPath(SkPathBuilder* dst, const SkPath& src, SkStrokeRec* rec,
                                const SkRect* cullRect, const SkPathEffectBase::DashInfo& info) {
    if (!ValidDashPath(info.fPhase, info.fIntervals)) { return false; }
    SkScalar initialDashLength = 0, intervalLength = 0;
    size_t initialDashIndex = 0;
    CalcDashParameters(info.fPhase, info.fIntervals, &initialDashLength, &initialDashIndex, &intervalLength);
    return InternalFilter(dst, src, rec, cullRect, info.fIntervals, initialDashLength,
                          initialDashIndex, intervalLength, info.fPhase);
}

bool SkDashPath::ValidDashPath(SkScalar phase, SkSpan<const SkScalar> intervals) {
    return skia_rs_dash_valid_path(phase, intervals.data(), intervals.size());
}

std::optional<SkPath> SkParsePath::FromSVGString(const char data[]) {
    if (!data) { return {}; }
    auto* buf = skia_rs_parse_path_from_svg(reinterpret_cast<const uint8_t*>(data), strlen(data));
    if (!buf) { return {}; }
    size_t npts = 0, nvbs = 0, ncns = 0;
    const SkPoint* pts = reinterpret_cast<const SkPoint*>(skia_rs_path_buf_points(buf, &npts));
    const uint8_t* vbs = skia_rs_path_buf_verbs(buf, &nvbs);
    const float* cns = skia_rs_path_buf_conics(buf, &ncns);
    auto meta = skia_rs_path_buf_meta(buf);
    SkPath path = SkPath::Raw({pts, npts}, {reinterpret_cast<const SkPathVerb*>(vbs), nvbs},
                              {cns, ncns}, static_cast<SkPathFillType>(meta.fill_type), meta.is_volatile);
    skia_rs_path_buf_free(buf);
    return path;
}

SkString SkParsePath::ToSVGString(const SkPath& path, PathEncoding encoding) {
    auto pts = path.points();
    auto vbs = path.verbs();
    auto cns = path.conicWeights();
    auto* rs = skia_rs_parse_path_to_svg(
            reinterpret_cast<const SkiaRsPoint*>(pts.data()), pts.size(),
            reinterpret_cast<const uint8_t*>(vbs.data()), vbs.size(),
            cns.data(), cns.size(), encoding == PathEncoding::Relative ? 1 : 0);
    if (!rs) { return SkString(); }
    size_t len = 0;
    const uint8_t* data = skia_rs_string_data(rs, &len);
    SkString out(reinterpret_cast<const char*>(data), len);
    skia_rs_string_free(rs);
    return out;
}
