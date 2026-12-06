/*
 * Safe Rust bridge for:
 *   - src/core/SkScan_AntiPath.cpp
 *   - src/core/SkScan_AAAPath.cpp
 * (Phase 1 Layer 3.2: skia-rs-scan)
 */

#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRegion.h"
#include "include/private/SkAssert.h"
#include "src/core/SkAAClip.h"
#include "src/core/SkBlitter.h"
#include "src/core/SkPathRaw.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkScan.h"
#include "src/core/SkScanPriv.h"
#include "src/rust_bridge/gen/skia_rs_scan.h"

#include <cstdint>

namespace skia_rs_scan_bridge {
SkiaRsBlitterVTable make_blitter_vtable(SkBlitter* blitter);
SkiaRsPathRawView to_path_raw_view(const SkPathRaw& raw);
}

namespace {
#ifndef SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
#define SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
inline const IRect* rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif
#ifndef SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
#define SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
inline const Rect* rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
#define SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
inline SkIRect from_rs(const IRect& r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
}  // namespace

void SkScan::AntiFillPath(const SkPathRaw& path,
                          const SkRegion& origClip,
                          SkBlitter* blitter,
                          bool forceRLE) {
    if (origClip.isEmpty()) {
        return;
    }

    const bool isInverse = path.isInverseFillType();
    SkRect pathBounds = path.bounds();
    IRect rawIr;
    int32_t action = skia_rs_scan_classify_anti_fill_path(
            rs(&pathBounds), rs(&origClip.getBounds()), isInverse, &rawIr);
    if (action == 0) {
        if (isInverse) { blitter->blitRegion(origClip); }
        return;
    }
    if (action == 1) {
        return;
    }
    if (action == 2) {
        SkScan::FillPath(path, origClip, blitter);
        return;
    }

    SkIRect ir = from_rs(rawIr);
    SkRegion tmpClipStorage;
    const SkRegion* clipRgn = &origClip;
    static constexpr int32_t kMaxClipCoord = 32767;
    if (const SkIRect& b = origClip.getBounds(); b.fRight > kMaxClipCoord || b.fBottom > kMaxClipCoord) {
        tmpClipStorage.op(origClip, SkIRect{0, 0, kMaxClipCoord, kMaxClipCoord}, SkRegion::kIntersect_Op);
        clipRgn = &tmpClipStorage;
    }

    SkScanClipper clipper(blitter, clipRgn, ir);
    if (!clipper.getBlitter()) {
        if (isInverse) { blitter->blitRegion(*clipRgn); }
        return;
    }

    SkASSERT(clipper.getClipRect() == nullptr || *clipper.getClipRect() == clipRgn->getBounds());
    blitter = clipper.getBlitter();
    if (isInverse) { sk_blit_above(blitter, ir, *clipRgn); }
    SkScan::AAAFillPath(path, blitter, ir, clipRgn->getBounds(), forceRLE);
    if (isInverse) { sk_blit_below(blitter, ir, *clipRgn); }
}

void SkScan::AntiFillPath(const SkPathRaw& raw, const SkRasterClip& clip, SkBlitter* blitter) {
    SkASSERT(raw.bounds().isFinite());
    if (clip.isEmpty()) {
        return;
    }
    if (clip.isBW()) {
        AntiFillPath(raw, clip.bwRgn(), blitter, false);
    } else {
        SkRegion tmp;
        SkAAClipBlitter aaBlitter;
        tmp.setRect(clip.getBounds());
        aaBlitter.init(blitter, &clip.aaRgn());
        AntiFillPath(raw, tmp, &aaBlitter, true);
    }
}

void SkScan::AAAFillPath(const SkPathRaw& path,
                         SkBlitter* blitter,
                         const SkIRect& ir,
                         const SkIRect& clipBounds,
                         bool forceRLE) {
    SkiaRsPathRawView view = skia_rs_scan_bridge::to_path_raw_view(path);
    SkiaRsBlitterVTable bvt = skia_rs_scan_bridge::make_blitter_vtable(blitter);
    skia_rs_scan_aaa_fill_path(&view, &bvt, rs(&ir), rs(&clipBounds), forceRLE);
}
