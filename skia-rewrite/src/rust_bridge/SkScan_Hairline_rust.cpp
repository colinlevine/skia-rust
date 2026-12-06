/*
 * Safe Rust bridge for:
 *   - src/core/SkScan_Hairline.cpp
 *   - src/core/SkScan_Antihair.cpp
 * (Phase 1 Layer 3.2: skia-rs-scan)
 */

#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRegion.h"
#include "include/core/SkScalar.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFixed.h"
#include "src/core/SkAAClip.h"
#include "src/core/SkBlitter.h"
#include "src/core/SkPathRaw.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkScan.h"
#include "src/rust_bridge/gen/skia_rs_scan.h"

#include <cstddef>
#include <cstdint>

namespace skia_rs_scan_bridge {
SkiaRsBlitterVTable make_blitter_vtable(SkBlitter* blitter);
SkiaRsRegionClipVTable make_region_vtable(const SkRegion* clip);
SkiaRsPathRawView to_path_raw_view(const SkPathRaw& raw);
}

using namespace skia_rs_scan_bridge;

namespace {
#ifndef SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
#define SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
inline const IRect* rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif
#ifndef SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
#define SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
inline const Rect* rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
inline const SkiaRsPoint* rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
#define SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
inline SkIRect from_rs(const IRect& r) { return {r.left, r.top, r.right, r.bottom}; }
#endif

void hair_path_dispatch(const SkPathRaw& raw,
                        const SkRasterClip& rclip,
                        SkBlitter* blitter,
                        SkPaint::Cap capStyle,
                        bool isAnti) {
    if (raw.empty()) {
        return;
    }
    SkRect rawBounds = raw.bounds();
    uint8_t cap = static_cast<uint8_t>(capStyle);
    SkIRect ibounds = from_rs(skia_rs_scan_hair_path_bounds(rs(&rawBounds), cap));
    if (rclip.quickReject(ibounds)) {
        return;
    }

    SkAAClipBlitterWrapper wrap;
    SkBlitterClipper clipper;
    const SkRegion* clip = nullptr;
    SkBlitter* clippedBlitter = nullptr;

    if (!rclip.quickContains(ibounds)) {
        if (rclip.isBW()) {
            clip = &rclip.bwRgn();
        } else {
            wrap.init(rclip, blitter);
            blitter = wrap.getBlitter();
            clip = &wrap.getRgn();
        }
        if (!isAnti && clip && !clip->isEmpty()) {
            clippedBlitter = clipper.apply(blitter, clip);
        }
    }

    SkiaRsPathRawView view = to_path_raw_view(raw);
    SkiaRsBlitterVTable origVt = make_blitter_vtable(blitter);
    SkiaRsBlitterVTable clippedVt = clippedBlitter ? make_blitter_vtable(clippedBlitter) : origVt;
    if (clip) {
        SkiaRsRegionClipVTable rvt = make_region_vtable(clip);
        skia_rs_scan_hair_path_clipped(
                &view, &rvt, rclip.isRect(), &origVt, clippedBlitter ? &clippedVt : nullptr, cap, isAnti);
    } else {
        skia_rs_scan_hair_path_clipped(&view, nullptr, rclip.isRect(), &origVt, nullptr, cap, isAnti);
    }
}
}  // namespace

// ============================================================================
// SkScan_Hairline (replaces src/core/SkScan_Hairline.cpp)
// ============================================================================

void SkScan::HairLineRgn(SkSpan<const SkPoint> src, const SkRegion* clip, SkBlitter* origBlitter) {
    if (src.size() < 2) {
        return;
    }
    SkBlitterClipper clipper;
    SkiaRsBlitterVTable origVt = make_blitter_vtable(origBlitter);
    if (clip) {
        SkiaRsBlitterVTable clippedVt = make_blitter_vtable(clipper.apply(origBlitter, clip));
        SkiaRsRegionClipVTable rvt = make_region_vtable(clip);
        skia_rs_scan_hair_line_rgn(rs(src.data()), src.size(), &rvt, &origVt, &clippedVt);
    } else {
        skia_rs_scan_hair_line_rgn(rs(src.data()), src.size(), nullptr, &origVt, nullptr);
    }
}

void SkScan::HairRect(const SkRect& rect, const SkRasterClip& clip, SkBlitter* blitter) {
    SkAAClipBlitterWrapper wrapper;
    SkBlitterClipper clipper;
    IRect rawR;
    if (!skia_rs_scan_hair_rect_bounds(rs(&rect), rs(&clip.getBounds()), &rawR)) {
        return;
    }
    SkIRect r = from_rs(rawR);
    if (clip.quickReject(r)) {
        return;
    }
    if (!clip.quickContains(r)) {
        const SkRegion* clipRgn;
        if (clip.isBW()) {
            clipRgn = &clip.bwRgn();
        } else {
            wrapper.init(clip, blitter);
            clipRgn = &wrapper.getRgn();
            blitter = wrapper.getBlitter();
        }
        blitter = clipper.apply(blitter, clipRgn);
    }
    SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
    skia_rs_scan_hair_rect_emit(&rawR, &bvt);
}

void SkScan::HairPath(const SkPathRaw& raw, const SkRasterClip& clip, SkBlitter* blitter) {
    hair_path_dispatch(raw, clip, blitter, SkPaint::kButt_Cap, false);
}
void SkScan::AntiHairPath(const SkPathRaw& raw, const SkRasterClip& clip, SkBlitter* blitter) {
    hair_path_dispatch(raw, clip, blitter, SkPaint::kButt_Cap, true);
}
void SkScan::HairSquarePath(const SkPathRaw& raw, const SkRasterClip& clip, SkBlitter* blitter) {
    hair_path_dispatch(raw, clip, blitter, SkPaint::kSquare_Cap, false);
}
void SkScan::AntiHairSquarePath(const SkPathRaw& raw, const SkRasterClip& clip, SkBlitter* blitter) {
    hair_path_dispatch(raw, clip, blitter, SkPaint::kSquare_Cap, true);
}
void SkScan::HairRoundPath(const SkPathRaw& raw, const SkRasterClip& clip, SkBlitter* blitter) {
    hair_path_dispatch(raw, clip, blitter, SkPaint::kRound_Cap, false);
}
void SkScan::AntiHairRoundPath(const SkPathRaw& raw, const SkRasterClip& clip, SkBlitter* blitter) {
    hair_path_dispatch(raw, clip, blitter, SkPaint::kRound_Cap, true);
}

void SkScan::FrameRect(const SkRect& r, const SkPoint& strokeSize,
                       const SkRasterClip& clip, SkBlitter* blitter) {
    SkASSERT(strokeSize.fX >= 0 && strokeSize.fY >= 0);
    if (strokeSize.fX < 0 || strokeSize.fY < 0 || clip.isEmpty()) {
        return;
    }
    SkAAClipBlitterWrapper wrapper;
    const SkRegion* rgn;
    if (clip.isBW()) {
        rgn = &clip.bwRgn();
    } else {
        wrapper.init(clip, blitter);
        rgn = &wrapper.getRgn();
        blitter = wrapper.getBlitter();
    }
    SkiaRsRegionClipVTable rvt = make_region_vtable(rgn);
    SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
    skia_rs_scan_frame_rect(rs(&r), rs(&strokeSize), &rvt, &bvt);
}

void SkScan::HairLine(SkSpan<const SkPoint> pts, const SkRasterClip& clip, SkBlitter* blitter) {
    if (clip.isBW()) {
        HairLineRgn(pts, &clip.bwRgn(), blitter);
    } else {
        const SkRegion* clipRgn = nullptr;
        const auto r = SkRect::BoundsOrEmpty(pts).makeOutset(SK_ScalarHalf, SK_ScalarHalf);
        SkAAClipBlitterWrapper wrap;
        if (!clip.quickContains(r.roundOut())) {
            wrap.init(clip, blitter);
            blitter = wrap.getBlitter();
            clipRgn = &wrap.getRgn();
        }
        HairLineRgn(pts, clipRgn, blitter);
    }
}

void SkScan::AntiHairLine(SkSpan<const SkPoint> pts, const SkRasterClip& clip, SkBlitter* blitter) {
    if (clip.isBW()) {
        AntiHairLineRgn(pts, &clip.bwRgn(), blitter);
    } else {
        const SkRegion* clipRgn = nullptr;
        SkAAClipBlitterWrapper wrap;
        if (!clip.quickContains(SkRect::BoundsOrEmpty(pts).roundOut().makeOutset(1, 1))) {
            wrap.init(clip, blitter);
            blitter = wrap.getBlitter();
            clipRgn = &wrap.getRgn();
        }
        AntiHairLineRgn(pts, clipRgn, blitter);
    }
}

// ============================================================================
// SkScan_Antihair (replaces src/core/SkScan_Antihair.cpp)
// ============================================================================

void SkScan::AntiHairLineRgn(SkSpan<const SkPoint> src, const SkRegion* clip, SkBlitter* blitter) {
    if (src.size() < 2 || (clip && clip->isEmpty())) {
        return;
    }
    SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
    if (clip) {
        SkiaRsRegionClipVTable rvt = make_region_vtable(clip);
        skia_rs_scan_anti_hair_line_rgn(rs(src.data()), src.size(), &rvt, &bvt);
    } else {
        skia_rs_scan_anti_hair_line_rgn(rs(src.data()), src.size(), nullptr, &bvt);
    }
}

void SkScan::AntiHairRect(const SkRect& rect, const SkRasterClip& clip, SkBlitter* blitter) {
    SkPoint pts[5] = {
        {rect.fLeft, rect.fTop}, {rect.fRight, rect.fTop},
        {rect.fRight, rect.fBottom}, {rect.fLeft, rect.fBottom}, {rect.fLeft, rect.fTop},
    };
    SkScan::AntiHairLine(pts, clip, blitter);
}

void SkScan::AntiFillXRect(const SkXRect& xr, const SkRegion* clip, SkBlitter* blitter) {
    SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
    if (clip) {
        SkiaRsRegionClipVTable rvt = make_region_vtable(clip);
        skia_rs_scan_anti_fill_xrect(rs(&xr), &rvt, &bvt);
    } else {
        skia_rs_scan_anti_fill_xrect(rs(&xr), nullptr, &bvt);
    }
}

void SkScan::AntiFillXRect(const SkXRect& xr, const SkRasterClip& clip, SkBlitter* blitter) {
    if (clip.isBW()) {
        AntiFillXRect(xr, &clip.bwRgn(), blitter);
    } else {
        SkIRect outerBounds;
        XRect_roundOut(xr, &outerBounds);
        if (clip.quickContains(outerBounds)) {
            AntiFillXRect(xr, nullptr, blitter);
        } else {
            SkAAClipBlitterWrapper wrapper(clip, blitter);
            AntiFillXRect(xr, &wrapper.getRgn(), wrapper.getBlitter());
        }
    }
}

void SkScan::AntiFillRect(const SkRect& origR, const SkRegion* clip, SkBlitter* blitter) {
    SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
    if (clip) {
        SkiaRsRegionClipVTable rvt = make_region_vtable(clip);
        skia_rs_scan_anti_fill_rect(rs(&origR), &rvt, &bvt);
    } else {
        skia_rs_scan_anti_fill_rect(rs(&origR), nullptr, &bvt);
    }
}

void SkScan::AntiFillRect(const SkRect& r, const SkRasterClip& clip, SkBlitter* blitter) {
    if (clip.isBW()) {
        AntiFillRect(r, &clip.bwRgn(), blitter);
    } else {
        SkAAClipBlitterWrapper wrap(clip, blitter);
        AntiFillRect(r, &wrap.getRgn(), wrap.getBlitter());
    }
}

void SkScan::AntiFrameRect(const SkRect& r, const SkPoint& strokeSize,
                           const SkRegion* clip, SkBlitter* blitter) {
    SkASSERT(strokeSize.fX >= 0 && strokeSize.fY >= 0);
    AntiFrameRectParams params = skia_rs_scan_anti_frame_rect_setup(rs(&r), rs(&strokeSize));
    SkIRect outerRect = from_rs(params.outer_rect);

    SkBlitterClipper clipper;
    if (clip) {
        if (clip->quickReject(outerRect)) {
            return;
        }
        if (!clip->contains(outerRect)) {
            blitter = clipper.apply(blitter, clip, &outerRect);
        }
    }
    SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
    skia_rs_scan_anti_frame_rect_draw(rs(&r), rs(&strokeSize), &params, &bvt);
}

void SkScan::AntiFrameRect(const SkRect& r, const SkPoint& strokeSize,
                           const SkRasterClip& clip, SkBlitter* blitter) {
    if (clip.isBW()) {
        AntiFrameRect(r, strokeSize, &clip.bwRgn(), blitter);
    } else {
        SkAAClipBlitterWrapper wrap(clip, blitter);
        AntiFrameRect(r, strokeSize, &wrap.getRgn(), wrap.getBlitter());
    }
}
