/*
 * Safe Rust bridge for:
 *   - src/core/SkScan.cpp
 *   - src/core/SkScan_Path.cpp
 * (Phase 1 Layer 3.2: skia-rs-scan)
 */

#include "include/core/SkImageInfo.h"
#include "include/core/SkPath.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRegion.h"
#include "include/core/SkScalar.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFixed.h"
#include "include/private/SkMath.h"
#include "src/core/SkAAClip.h"
#include "src/core/SkBlitter.h"
#include "src/core/SkMask.h"
#include "src/core/SkPathRaw.h"
#include "src/core/SkPathRawShapes.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkScan.h"
#include "src/core/SkScanPriv.h"
#include "src/rust_bridge/gen/skia_rs_geometry.h"
#include "src/rust_bridge/gen/skia_rs_scan.h"

#include <cstddef>
#include <cstdint>

static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkRect) == sizeof(Rect));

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
#ifndef SKIA_RS_U_IRect_anonymous_to_rs_const_SkIRect_fe1d8f
#define SKIA_RS_U_IRect_anonymous_to_rs_const_SkIRect_fe1d8f
inline IRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_Rect_anonymous_to_rs_const_SkRect_766e68
#define SKIA_RS_U_Rect_anonymous_to_rs_const_SkRect_766e68
inline Rect to_rs(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif

template <bool Hori>
void direct_or_blit_line(void* ctx, int32_t a, int32_t stop, int32_t fb, int32_t db) {
    auto* blitter = static_cast<SkBlitter*>(ctx);
    auto step_px = [&](auto writer) {
        do {
            if constexpr (Hori) { writer(a, fb >> 16); } else { writer(fb >> 16, a); }
            fb += db;
        } while (++a < stop);
    };
    if (auto direct = blitter->canDirectBlit()) {
        const auto pm = direct->pm;
        const auto v = direct->value;
        switch (pm.info().bytesPerPixel()) {
            case 1: step_px([&](int x, int y) { *pm.writable_addr8(x, y) = v; }); break;
            case 2: step_px([&](int x, int y) { *pm.writable_addr16(x, y) = v; }); break;
            case 4: step_px([&](int x, int y) { *pm.writable_addr32(x, y) = v; }); break;
            case 8: step_px([&](int x, int y) { *pm.writable_addr64(x, y) = v; }); break;
        }
    } else {
        step_px([&](int x, int y) { blitter->blitH(x, y, 1); });
    }
}
}  // namespace

namespace skia_rs_scan_bridge {

SkiaRsBlitterVTable make_blitter_vtable(SkBlitter* blitter) {
    return {
        blitter,
        +[](void* ctx, int32_t x, int32_t y, int32_t w) {
            static_cast<SkBlitter*>(ctx)->blitH(x, y, w);
        },
        +[](void* ctx, int32_t x, int32_t y, uint8_t* aa, int16_t* runs) {
            static_cast<SkBlitter*>(ctx)->blitAntiH(x, y, aa, runs);
        },
        +[](void* ctx, int32_t x, int32_t y, int32_t h, uint8_t a) {
            static_cast<SkBlitter*>(ctx)->blitV(x, y, h, a);
        },
        +[](void* ctx, int32_t x, int32_t y, int32_t w, int32_t h) {
            static_cast<SkBlitter*>(ctx)->blitRect(x, y, w, h);
        },
        +[](void* ctx, int32_t x, int32_t y, int32_t w, int32_t h, uint8_t la, uint8_t ra) {
            static_cast<SkBlitter*>(ctx)->blitAntiRect(x, y, w, h, la, ra);
        },
        +[](void* ctx, int32_t x, int32_t y, uint8_t a0, uint8_t a1) {
            static_cast<SkBlitter*>(ctx)->blitAntiH2(x, y, a0, a1);
        },
        +[](void* ctx, int32_t x, int32_t y, uint8_t a0, uint8_t a1) {
            static_cast<SkBlitter*>(ctx)->blitAntiV2(x, y, a0, a1);
        },
        +[](void* ctx, const uint8_t* img, const IRect* bounds, uint32_t rb, const IRect* clip) {
            SkMask mask(img, from_rs(*bounds), rb, SkMask::kA8_Format);
            static_cast<SkBlitter*>(ctx)->blitMask(mask, from_rs(*clip));
        },
        +[](void* ctx, const Rect* r) {
            static_cast<SkBlitter*>(ctx)->blitFatAntiRect({r->left, r->top, r->right, r->bottom});
        },
        +[](void* ctx) -> int32_t {
            return static_cast<SkBlitter*>(ctx)->requestRowsPreserved();
        },
        direct_or_blit_line<true>,
        direct_or_blit_line<false>,
    };
}

SkiaRsRegionClipVTable make_region_vtable(const SkRegion* clip) {
    return {
        clip,
        to_rs(clip->getBounds()),
        clip->isEmpty(),
        clip->isRect(),
        {0, 0, 0, 0, 0, 0},
        +[](const void* ctx, const IRect* r) -> bool {
            return static_cast<const SkRegion*>(ctx)->quickContains(from_rs(*r));
        },
        +[](const void* ctx, const IRect* query, void (*cb)(void*, const IRect*), void* cb_ctx) {
            for (SkRegion::Cliperator cliper(*static_cast<const SkRegion*>(ctx), from_rs(*query));
                 !cliper.done();
                 cliper.next()) {
                IRect rr = to_rs(cliper.rect());
                cb(cb_ctx, &rr);
            }
        },
    };
}

SkiaRsPathRawView to_path_raw_view(const SkPathRaw& raw) {
    return {
        rs(raw.fPoints.data()),
        raw.fPoints.size(),
        reinterpret_cast<const uint8_t*>(raw.fVerbs.data()),
        raw.fVerbs.size(),
        raw.fConics.data(),
        raw.fConics.size(),
        to_rs(raw.fBounds),
        static_cast<uint8_t>(raw.fFillType),
        static_cast<uint8_t>(raw.fConvexity),
        raw.fSegmentMask,
        {0, 0, 0, 0, 0},
    };
}

}  // namespace skia_rs_scan_bridge

namespace skia_rs_region_bridge {
const int32_t* get_complex_runs(const SkRegion& rgn, size_t* out_len);
}  // namespace skia_rs_region_bridge

using namespace skia_rs_scan_bridge;

namespace {
bool clip_to_limit(const SkRegion& orig, SkRegion* reduced) {
    constexpr int32_t kLimit = 32767 >> 1;
    const SkIRect limitR = SkIRect::MakeLTRB(-kLimit, -kLimit, kLimit, kLimit);
    if (limitR.contains(orig.getBounds())) {
        return false;
    }
    reduced->op(orig, limitR, SkRegion::kIntersect_Op);
    return true;
}

template <typename RectT, typename Fn>
void fill_rect_rgn(const RectT& r, const SkRegion* clip, SkBlitter* blitter, Fn fn) {
    SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
    if (clip) {
        SkiaRsRegionClipVTable rvt = make_region_vtable(clip);
        fn(rs(&r), &rvt, &bvt);
    } else {
        fn(rs(&r), nullptr, &bvt);
    }
}

template <typename RectT, typename Fn>
void fill_rect_rclip(const RectT& r, const SkRasterClip& clip, SkBlitter* blitter, Fn fn) {
    if (clip.isEmpty() || r.isEmpty()) {
        return;
    }
    if (clip.isBW()) {
        fn(r, &clip.bwRgn(), blitter);
        return;
    }
    SkAAClipBlitterWrapper wrapper(clip, blitter);
    fn(r, &wrapper.getRgn(), wrapper.getBlitter());
}
}  // namespace

// ============================================================================
// SkScan (replaces src/core/SkScan.cpp)
// ============================================================================

void SkScan::FillIRect(const SkIRect& r, const SkRegion* clip, SkBlitter* blitter) {
    fill_rect_rgn(r, clip, blitter, skia_rs_scan_fill_irect);
}
void SkScan::FillXRect(const SkXRect& xr, const SkRegion* clip, SkBlitter* blitter) {
    fill_rect_rgn(xr, clip, blitter, skia_rs_scan_fill_xrect);
}
void SkScan::FillRect(const SkRect& r, const SkRegion* clip, SkBlitter* blitter) {
    fill_rect_rgn(r, clip, blitter, skia_rs_scan_fill_rect);
}

void SkScan::FillIRect(const SkIRect& r, const SkRasterClip& clip, SkBlitter* blitter) {
    fill_rect_rclip(r, clip, blitter,
                    static_cast<void (*)(const SkIRect&, const SkRegion*, SkBlitter*)>(FillIRect));
}
void SkScan::FillXRect(const SkXRect& xr, const SkRasterClip& clip, SkBlitter* blitter) {
    fill_rect_rclip(xr, clip, blitter,
                    static_cast<void (*)(const SkXRect&, const SkRegion*, SkBlitter*)>(FillXRect));
}
void SkScan::FillRect(const SkRect& r, const SkRasterClip& clip, SkBlitter* blitter) {
    fill_rect_rclip(r, clip, blitter,
                    static_cast<void (*)(const SkRect&, const SkRegion*, SkBlitter*)>(FillRect));
}

// ============================================================================
// SkScan_Path (replaces src/core/SkScan_Path.cpp)
// ============================================================================

void sk_blit_above(SkBlitter* blitter, const SkIRect& ir, const SkRegion& clip) {
    const SkIRect& cr = clip.getBounds();
    SkIRect tmp{cr.fLeft, cr.fTop, cr.fRight, ir.fTop};
    if (!tmp.isEmpty()) {
        blitter->blitRectRegion(tmp, clip);
    }
}

void sk_blit_below(SkBlitter* blitter, const SkIRect& ir, const SkRegion& clip) {
    const SkIRect& cr = clip.getBounds();
    SkIRect tmp{cr.fLeft, ir.fBottom, cr.fRight, cr.fBottom};
    if (!tmp.isEmpty()) {
        blitter->blitRectRegion(tmp, clip);
    }
}

SkScanClipper::SkScanClipper(SkBlitter* blitter,
                             const SkRegion* clip,
                             const SkIRect& ir,
                             bool skipRejectTest,
                             bool irPreClipped) {
    fBlitter = nullptr;
    fClipRect = nullptr;

    if (clip) {
        fClipRect = &clip->getBounds();
        if (!skipRejectTest && !SkIRect::Intersects(*fClipRect, ir)) {
            return;
        }
        if (clip->isRect()) {
            if (!irPreClipped && fClipRect->contains(ir)) {
#ifdef SK_DEBUG
                fRectClipCheckBlitter.init(blitter, *fClipRect);
                blitter = &fRectClipCheckBlitter;
#endif
                fClipRect = nullptr;
            } else if (irPreClipped ||
                       fClipRect->fLeft > ir.fLeft || fClipRect->fRight < ir.fRight) {
                fRectBlitter.init(blitter, *fClipRect);
                blitter = &fRectBlitter;
            } else {
#ifdef SK_DEBUG
                fRectClipCheckBlitter.init(blitter, *fClipRect);
                blitter = &fRectClipCheckBlitter;
#endif
            }
        } else {
            fRgnBlitter.init(blitter, clip);
            blitter = &fRgnBlitter;
        }
    }
    fBlitter = blitter;
}

void SkScan::FillPath(const SkPathRaw& raw, const SkRegion& origClip, SkBlitter* blitter) {
    if (origClip.isEmpty()) {
        return;
    }
    const SkRegion* clipPtr = &origClip;
    SkRegion finiteClip;
    if (clip_to_limit(origClip, &finiteClip)) {
        if (finiteClip.isEmpty()) {
            return;
        }
        clipPtr = &finiteClip;
    }

    SkRect rawBounds = raw.bounds();
    IRect rawIr;
    bool irPreClipped = false;
    skia_rs_scan_compute_fill_path_bounds(rs(&rawBounds), &rawIr, &irPreClipped);
    SkIRect ir = from_rs(rawIr);
    if (ir.isEmpty()) {
        if (raw.isInverseFillType()) {
            blitter->blitRegion(*clipPtr);
        }
        return;
    }

    if (clipPtr->isComplex()) {
        const SkIRect& clipBounds = clipPtr->getBounds();
        if (!raw.isInverseFillType() && !SkIRect::Intersects(clipBounds, ir)) {
            return;
        }
        if (raw.isInverseFillType()) {
            sk_blit_above(blitter, ir, *clipPtr);
        }
        size_t clipRunLen = 0;
        const int32_t* clipRuns = skia_rs_region_bridge::get_complex_runs(*clipPtr, &clipRunLen);
        SkiaRsPathRawView view = to_path_raw_view(raw);
        SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
        skia_rs_scan_fill_path_rgn_clipped(
                &view, rs(&clipBounds), clipRuns, clipRunLen, &bvt, ir.fTop, ir.fBottom);
        if (raw.isInverseFillType()) {
            sk_blit_below(blitter, ir, *clipPtr);
        }
        return;
    }

    SkScanClipper clipper(blitter, clipPtr, ir, raw.isInverseFillType(), irPreClipped);
    blitter = clipper.getBlitter();
    if (blitter) {
        if (raw.isInverseFillType()) {
            sk_blit_above(blitter, ir, *clipPtr);
        }
        SkASSERT(clipper.getClipRect() == nullptr ||
                 *clipper.getClipRect() == clipPtr->getBounds());
        SkiaRsPathRawView view = to_path_raw_view(raw);
        SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
        skia_rs_scan_fill_path_clipped(&view, rs(&clipPtr->getBounds()), &bvt,
                                       ir.fTop, ir.fBottom, clipper.getClipRect() == nullptr);
        if (raw.isInverseFillType()) {
            sk_blit_below(blitter, ir, *clipPtr);
        }
    }
}

bool SkScan::PathRequiresTiling(const SkIRect& bounds) {
    return skia_rs_scan_path_requires_tiling(rs(&bounds));
}

void SkScan::FillTriangle(const SkPoint pts[], const SkRasterClip& clip, SkBlitter* blitter) {
    if (clip.isEmpty()) {
        return;
    }
    const auto r = SkRect::Bounds({pts, 3});
    if (!r) {
        return;
    }
    const SkScalar limit = SK_MaxS16 >> 1;
    if (!SkRect::MakeLTRB(-limit, -limit, limit, limit).contains(*r)) {
        SkPathRawShapes::Triangle tri({pts, 3}, *r);
        FillPath(tri, clip, blitter);
        return;
    }

    SkIRect ir = from_rs(skia_rs_scan_conservative_round_to_int(rs(&*r)));
    if (ir.isEmpty() || !SkIRect::Intersects(ir, clip.getBounds())) {
        return;
    }

    SkAAClipBlitterWrapper wrap;
    const SkRegion* clipRgn;
    if (clip.isBW()) {
        clipRgn = &clip.bwRgn();
    } else {
        wrap.init(clip, blitter);
        clipRgn = &wrap.getRgn();
        blitter = wrap.getBlitter();
    }

    SkScanClipper clipper(blitter, clipRgn, ir);
    if ((blitter = clipper.getBlitter())) {
        SkiaRsBlitterVTable bvt = make_blitter_vtable(blitter);
        skia_rs_scan_fill_triangle_clipped(rs(pts), rs(clipper.getClipRect()), &bvt, rs(&ir));
    }
}

void SkScan::FillPath(const SkPathRaw& raw, const SkRasterClip& clip, SkBlitter* blitter) {
    if (clip.isEmpty()) {
        return;
    }
    if (clip.isBW()) {
        SkScan::FillPath(raw, clip.bwRgn(), blitter);
    } else {
        SkRegion tmp;
        SkAAClipBlitter aaBlitter;
        tmp.setRect(clip.getBounds());
        aaBlitter.init(blitter, &clip.aaRgn());
        SkScan::FillPath(raw, tmp, &aaBlitter);
    }
}
