/*
 * Safe Rust bridge for:
 *   src/core/SkDraw.cpp
 *   src/core/SkDraw_atlas.cpp
 *   src/core/SkDraw_text.cpp
 *   src/core/SkDraw_vertices.cpp
 * (Phase 1 Layer 5.3 skia-rs-canvas, GN target :core).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkRegion.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypes.h"
#include "include/core/SkVertices.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkCPUTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFixed.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAAClip.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkAutoBlitterChoose.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkBlitter.h"
#include "src/core/SkBlitter_A8.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkConvertPixels.h"
#include "src/core/SkCoreBlitters.h"
#include "src/core/SkDevice.h"
#include "src/core/SkDraw.h"
#include "src/core/SkDrawProcs.h"
#include "src/core/SkDrawTypes.h"
#include "src/core/SkEffectPriv.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkGlyphRunPainter.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkMatrixUtils.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkPathData.h"
#include "src/core/SkPathEffectBase.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkPathRawShapes.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkScan.h"
#include "src/core/SkSurfacePriv.h"
#include "src/core/SkTLazy.h"
#include "src/core/SkVertState.h"
#include "src/core/SkVerticesPriv.h"
#include "src/core/SkZip.h"
#include "src/image/SkImage_Raster.h"
#include "src/rust_bridge/gen/skia_rs_canvas.h"
#include "src/shaders/SkImageShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/shaders/SkTransformShader.h"
#include "src/shaders/SkTriColorShader.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <utility>

class SkCanvas;
class SkResourceCache;
namespace sktext { class GlyphRunList; }
using namespace skia_private;

static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkPoint3) == sizeof(Point3));
static_assert(sizeof(SkMatrix) == sizeof(Matrix));
static_assert(sizeof(SkRSXform) == sizeof(RSXform));
static_assert(sizeof(SkXRect) == sizeof(XRect));

namespace {
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
#define SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
inline const Matrix* rs(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline Matrix* rs(SkMatrix* m) { return reinterpret_cast<Matrix*>(m); }
#ifndef SKIA_RS_U_Rect_anonymous_rs_SkRect_b91a11
#define SKIA_RS_U_Rect_anonymous_rs_SkRect_b91a11
inline Rect* rs(SkRect* r) { return reinterpret_cast<Rect*>(r); }
#endif
#ifndef SKIA_RS_U_IRect_anonymous_rs_SkIRect_b7e3a0
#define SKIA_RS_U_IRect_anonymous_rs_SkIRect_b7e3a0
inline IRect* rs(SkIRect* r) { return reinterpret_cast<IRect*>(r); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
inline SkiaRsPoint* rs(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
inline const SkiaRsPoint* rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_Rect_anonymous_to_rs_const_SkRect_766e68
#define SKIA_RS_U_Rect_anonymous_to_rs_const_SkRect_766e68
inline Rect to_rs(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_IRect_anonymous_to_rs_const_SkIRect_fe1d8f
#define SKIA_RS_U_IRect_anonymous_to_rs_const_SkIRect_fe1d8f
inline IRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
inline SkiaRsPoint to_rs(const SkPoint& p) { return {p.fX, p.fY}; }
inline Point3 to_rs(const SkPoint3& p) { return {p.fX, p.fY, p.fZ}; }
inline RSXform to_rs(const SkRSXform& x) { return {x.fSCos, x.fSSin, x.fTx, x.fTy}; }
#ifndef SKIA_RS_U_SkRect_anonymous_from_rs_const_Rect_6fb8e0
#define SKIA_RS_U_SkRect_anonymous_from_rs_const_Rect_6fb8e0
inline SkRect from_rs(const Rect& r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
#define SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
inline SkIRect from_rs(const IRect& r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
#ifndef SKIA_RS_U_SkPoint_anonymous_from_rs_const_SkiaRsPoint_d14178
#define SKIA_RS_U_SkPoint_anonymous_from_rs_const_SkiaRsPoint_d14178
inline SkPoint from_rs(const SkiaRsPoint& p) { return {p.x, p.y}; }
#endif
#ifndef SKIA_RS_U_SkMatrix_anonymous_from_rs_const_Matrix_5fec17
#define SKIA_RS_U_SkMatrix_anonymous_from_rs_const_Matrix_5fec17
inline SkMatrix from_rs(const Matrix& m) { SkMatrix o; memcpy(static_cast<void*>(&o), &m, sizeof(o)); return o; }
#endif
}  // namespace

// ============================================================================
// SkDraw.cpp
// ============================================================================

namespace skcpu {

static SkPaint make_paint_with_image(const SkPaint& origPaint, const SkBitmap& bitmap,
                                     const SkSamplingOptions& sampling, SkMatrix* matrix,
                                     sk_sp<SkMipmap> mips = nullptr) {
    SkPaint paint(origPaint);
    auto img = SkImage_Raster::MakeFromBitmap(bitmap, SkCopyPixelsMode::kNever, std::move(mips));
    paint.setShader(img->makeShaderForPaint(
            origPaint, SkTileMode::kClamp, SkTileMode::kClamp, sampling, matrix));
    return paint;
}

Draw::Draw() { fBlitterChooser = SkBlitter::Choose; }

struct PtProcRec {
    SK_ONLY_STACK_ALLOCATABLE;
    SkCanvas::PointMode fMode;
    const SkPaint* fPaint;
    const SkRegion* fClip;
    const SkRasterClip* fRC;
    SkRect fClipBounds;
    SkScalar fRadius;
    using Proc = void (*)(const PtProcRec&, SkSpan<const SkPoint>, SkBlitter*);
    bool init(SkCanvas::PointMode, const SkPaint&, const SkMatrix*, const SkRasterClip*);
    Proc chooseProc(SkBlitter** blitter);
private:
    SkAAClipBlitterWrapper fWrapper;
};

#define DIRECT_BLIT_LOOP(writable_method, value) \
    do { for (auto p : devPts) { \
        int x = SkScalarFloorToInt(p.fX), y = SkScalarFloorToInt(p.fY); \
        if (cr.contains(x, y)) { *pm.writable_method(x, y) = value; } \
    } } while (0)

static void bw_pt_hair_proc(const PtProcRec& rec, SkSpan<const SkPoint> devPts, SkBlitter* blitter) {
    if (const auto direct = blitter->canDirectBlit(); direct && rec.fClip->isRect()) {
        const SkIRect cr = rec.fClip->getBounds();
        auto pm = direct->pm;
        const auto v = direct->value;
        switch (pm.info().bytesPerPixel()) {
            case 1: DIRECT_BLIT_LOOP(writable_addr8, v); break;
            case 2: DIRECT_BLIT_LOOP(writable_addr16, v); break;
            case 4: DIRECT_BLIT_LOOP(writable_addr32, v); break;
            case 8: DIRECT_BLIT_LOOP(writable_addr64, v); break;
            default: SkASSERT(false);
        }
        return;
    }
    for (auto p : devPts) {
        int x = SkScalarFloorToInt(p.fX), y = SkScalarFloorToInt(p.fY);
        if (rec.fClip->contains(x, y)) { blitter->blitH(x, y, 1); }
    }
}
#undef DIRECT_BLIT_LOOP

template <bool AA>
static void line_hair_proc(const PtProcRec& rec, SkSpan<const SkPoint> devPts, SkBlitter* blitter) {
    for (size_t i = 0; i + 1 < devPts.size(); i += 2) {
        (AA ? SkScan::AntiHairLine : SkScan::HairLine)({&devPts[i], 2}, *rec.fRC, blitter);
    }
}
template <bool AA>
static void poly_hair_proc(const PtProcRec& rec, SkSpan<const SkPoint> devPts, SkBlitter* blitter) {
    (AA ? SkScan::AntiHairLine : SkScan::HairLine)(devPts, *rec.fRC, blitter);
}
template <bool AA>
static void square_proc(const PtProcRec& rec, SkSpan<const SkPoint> devPts, SkBlitter* blitter) {
    for (auto p : devPts) {
        SkRect r = from_rs(skia_rs_canvas_draw_make_square_rad(to_rs(p), rec.fRadius));
        if (r.intersect(rec.fClipBounds)) {
            SkXRect xr = from_rs(skia_rs_canvas_draw_make_xrect(to_rs(r)));
            if constexpr (AA) { SkScan::AntiFillXRect(xr, *rec.fRC, blitter); }
            else              { SkScan::FillXRect(xr, *rec.fRC, blitter); }
        }
    }
}

bool PtProcRec::init(SkCanvas::PointMode mode, const SkPaint& paint,
                     const SkMatrix* matrix, const SkRasterClip* rc) {
    PtProcInitResult res = skia_rs_canvas_draw_pt_proc_init(
            static_cast<int32_t>(mode), paint.getPathEffect() != nullptr,
            paint.getMaskFilter() != nullptr, paint.getStrokeWidth(),
            static_cast<int32_t>(paint.getStrokeCap()), rs(matrix), to_rs(rc->getBounds()));
    if (!res.valid) { return false; }
    fMode = mode; fPaint = &paint; fClip = nullptr; fRC = rc;
    fClipBounds = from_rs(res.clip_bounds);
    fRadius = res.radius;
    return true;
}

PtProcRec::Proc PtProcRec::chooseProc(SkBlitter** blitterPtr) {
    if (fRC->isBW()) {
        fClip = &fRC->bwRgn();
    } else {
        fWrapper.init(*fRC, *blitterPtr);
        fClip = &fWrapper.getRgn();
        *blitterPtr = fWrapper.getBlitter();
    }
    static constexpr Proc kProcs[] = {
        nullptr, square_proc<true>, line_hair_proc<true>, poly_hair_proc<true>,
        bw_pt_hair_proc, line_hair_proc<false>, poly_hair_proc<false>, square_proc<false>,
    };
    int32_t kind = skia_rs_canvas_draw_pt_proc_choose(
            static_cast<int32_t>(fMode), fPaint->isAntiAlias(), fPaint->getStrokeWidth(),
            static_cast<int32_t>(fPaint->getStrokeCap()), fRadius);
    return (kind >= 1 && kind <= 7) ? kProcs[kind] : nullptr;
}

void Draw::drawPoints(SkCanvas::PointMode mode, SkSpan<const SkPoint> points,
                      const SkPaint& paint, SkDevice* device) const {
    if (SkCanvas::kLines_PointMode == mode) { points = points.first(points.size() & ~1); }
    SkDEBUGCODE(this->validate();)
    if (points.empty() || fRC->isEmpty()) { return; }

    PtProcRec rec;
    if (!device && rec.init(mode, paint, fCTM, fRC)) {
        SkAutoBlitterChoose blitter(*this, nullptr, paint, SkRect::MakeEmpty());
        constexpr size_t kMaxDevPts = 32;
        SkPoint devPts[kMaxDevPts];
        SkBlitter* bltr = blitter.get();
        PtProcRec::Proc proc = rec.chooseProc(&bltr);
        const size_t backup = (SkCanvas::kPolygon_PointMode == mode);
        auto count = points.size();
        auto pts = points.data();
        do {
            size_t n = std::min(count, kMaxDevPts);
            fCTM->mapPoints({devPts, n}, {pts, n});
            if (!SkIsFinite(&devPts[0].fX, n * 2)) { return; }
            proc(rec, {devPts, n}, bltr);
            pts += n - backup;
            SkASSERT(count >= n);
            count -= n;
            if (count > 0) { count += backup; }
        } while (count != 0);
    } else {
        this->drawDevicePoints(mode, points, paint, device);
    }
}

static bool clipHandlesSprite(const SkRasterClip& clip, int x, int y, const SkPixmap& pmap) {
    return clip.isBW() || clip.quickContains(SkIRect::MakeXYWH(x, y, pmap.width(), pmap.height()));
}

void Draw::drawBitmap(const SkBitmap& bitmap, const SkMatrix& prematrix, const SkRect* dstBounds,
                      const SkSamplingOptions& sampling, const SkPaint& origPaint,
                      sk_sp<SkMipmap> mips) const {
    SkDEBUGCODE(this->validate();)
    if (fRC->isEmpty() || !bitmap.width() || !bitmap.height() ||
        bitmap.colorType() == kUnknown_SkColorType) { return; }

    SkTCopyOnFirstWrite<SkPaint> paint(origPaint);
    if (origPaint.getStyle() != SkPaint::kFill_Style) { paint.writable()->setStyle(SkPaint::kFill_Style); }

    SkMatrix matrix;
    SkIRect mappedIR;
    skia_rs_canvas_draw_mapped_bitmap_round_out(
            rs(fCTM), rs(&prematrix), bitmap.width(), bitmap.height(), rs(&matrix), rs(&mappedIR));
    if (fRC->quickReject(mappedIR)) { return; }

    if (!SkColorTypeIsAlphaOnly(bitmap.colorType()) &&
        SkTreatAsSprite(matrix, bitmap.dimensions(), sampling, paint->isAntiAlias())) {
        SkPixmap pmap;
        if (!bitmap.peekPixels(&pmap)) { return; }
        int ix = SkScalarRoundToInt(matrix.getTranslateX()), iy = SkScalarRoundToInt(matrix.getTranslateY());
        if (clipHandlesSprite(*fRC, ix, iy, pmap)) {
            SkSTArenaAlloc<kSkBlitterContextSize> allocator;
            if (auto* blitter = SkBlitter::ChooseSprite(fDst, *paint, pmap, ix, iy, &allocator, fRC->clipShader())) {
                SkScan::FillIRect(SkIRect::MakeXYWH(ix, iy, pmap.width(), pmap.height()), *fRC, blitter);
                return;
            }
        }
    }

    Draw draw(*this);
    draw.fCTM = &matrix;
#if defined(SK_SUPPORT_LEGACY_ALPHA_BITMAP_AS_COVERAGE)
    if (bitmap.colorType() == kAlpha_8_SkColorType && !paint->getColorFilter()) {
        draw.drawBitmapAsMask(bitmap, sampling, *paint, nullptr);
        return;
    }
#endif
    SkPaint paintWithShader = make_paint_with_image(*paint, bitmap, sampling, nullptr, mips);
    const SkRect srcBounds = SkRect::MakeIWH(bitmap.width(), bitmap.height());
    if (dstBounds) { this->drawRect(srcBounds, paintWithShader, &prematrix, dstBounds); }
    else           { draw.drawRect(srcBounds, paintWithShader); }
}

void Draw::drawSprite(const SkBitmap& bitmap, int x, int y, const SkPaint& origPaint) const {
    SkDEBUGCODE(this->validate();)
    if (fRC->isEmpty() || !bitmap.width() || !bitmap.height() ||
        bitmap.colorType() == kUnknown_SkColorType) { return; }
    const SkIRect bounds = SkIRect::MakeXYWH(x, y, bitmap.width(), bitmap.height());
    if (fRC->quickReject(bounds)) { return; }

    SkPaint paint(origPaint);
    paint.setStyle(SkPaint::kFill_Style);
    SkPixmap pmap;
    if (!bitmap.peekPixels(&pmap)) { return; }

    if (!paint.getColorFilter() && clipHandlesSprite(*fRC, x, y, pmap)) {
        SkSTArenaAlloc<kSkBlitterContextSize> allocator;
        if (auto* blitter = SkBlitter::ChooseSprite(fDst, paint, pmap, x, y, &allocator, fRC->clipShader())) {
            SkScan::FillIRect(bounds, *fRC, blitter);
            return;
        }
    }

    SkRect r = SkRect::Make(bounds);
    SkMatrix matrix = SkMatrix::Translate(r.fLeft, r.fTop);
    Draw draw(*this);
    draw.fCTM = &SkMatrix::I();
    draw.drawRect(r, make_paint_with_image(paint, bitmap, SkSamplingOptions(), &matrix));
}

void Draw::drawDevMask(const SkMask& srcM, const SkPaint& paint, const SkMatrix* paintMatrix) const {
    if (srcM.fBounds.isEmpty()) { return; }
    const SkMask* mask = &srcM;
    SkMaskBuilder dstM;
    if (paint.getMaskFilter() && as_MFB(paint.getMaskFilter())->filterMask(&dstM, srcM, *fCTM, nullptr)) {
        mask = &dstM;
    }
    SkAutoMaskFreeImage ami(dstM.image());
    SkAutoBlitterChoose blitterChooser(*this, paintMatrix, paint, SkRect::Make(dstM.bounds()));
    SkBlitter* blitter = blitterChooser.get();
    SkAAClipBlitterWrapper wrapper;
    const SkRegion* clipRgn;
    if (fRC->isBW()) {
        clipRgn = &fRC->bwRgn();
    } else {
        wrapper.init(*fRC, blitter);
        clipRgn = &wrapper.getRgn();
        blitter = wrapper.getBlitter();
    }
    blitter->blitMaskRegion(*mask, *clipRgn);
}

void Draw::drawBitmapAsMask(const SkBitmap& bitmap, const SkSamplingOptions& sampling,
                            const SkPaint& paint, const SkMatrix* paintMatrix) const {
    SkASSERT(bitmap.colorType() == kAlpha_8_SkColorType);
    if (fRC->isEmpty()) { return; }
    if (SkTreatAsSprite(*fCTM, bitmap.dimensions(), sampling, paint.isAntiAlias())) {
        SkPixmap pmap;
        if (!bitmap.peekPixels(&pmap)) { return; }
        SkMask mask(pmap.addr8(0, 0),
                    SkIRect::MakeXYWH(SkScalarRoundToInt(fCTM->getTranslateX()),
                                      SkScalarRoundToInt(fCTM->getTranslateY()),
                                      pmap.width(), pmap.height()),
                    SkToU32(pmap.rowBytes()), SkMask::kA8_Format);
        this->drawDevMask(mask, paint, paintMatrix);
        return;
    }
    SkASSERT(fDst.bounds().contains(fRC->getBounds()));
    TransformedMaskGeometry geom = skia_rs_canvas_draw_transformed_bitmap_mask(
            bitmap.width(), bitmap.height(), rs(fCTM), to_rs(fDst.bounds()), to_rs(fRC->getBounds()));
    if (!geom.valid) { return; }

    SkMaskBuilder mask;
    mask.bounds() = from_rs(geom.bounds);
    mask.format() = SkMask::kA8_Format;
    mask.rowBytes() = geom.row_bytes;
    size_t size = mask.computeImageSize();
    if (size == 0) { return; }
    AutoTMalloc<uint8_t> storage(size);
    mask.image() = storage.get();
    memset(mask.image(), 0, size);
    {
        SkBitmap device;
        device.installPixels(SkImageInfo::MakeA8(mask.fBounds.width(), mask.fBounds.height()),
                             mask.image(), mask.fRowBytes);
        SkCanvas c(device);
        c.translate(-SkIntToScalar(mask.fBounds.fLeft), -SkIntToScalar(mask.fBounds.fTop));
        c.concat(*fCTM);
        SkPaint tmpPaint;
        tmpPaint.setAntiAlias(paint.isAntiAlias());
        tmpPaint.setDither(paint.isDither());
        c.drawRect(SkRect::MakeIWH(bitmap.width(), bitmap.height()),
                   make_paint_with_image(tmpPaint, bitmap, sampling, nullptr));
    }
    this->drawDevMask(mask, paint, paintMatrix);
}

bool Draw::computeConservativeLocalClipBounds(SkRect* localBounds) const {
    return skia_rs_canvas_draw_conservative_local_clip(
            rs(fCTM), to_rs(fRC->getBounds()), fRC->isEmpty(), rs(localBounds));
}

void Draw::drawPaint(const SkPaint& paint) const {
    SkDEBUGCODE(this->validate();)
    if (fRC->isEmpty()) { return; }
    SkIRect devRect = SkIRect::MakeWH(fDst.width(), fDst.height());
    SkAutoBlitterChoose blitter(*this, nullptr, paint, SkRect::Make(devRect));
    SkScan::FillIRect(devRect, *fRC, blitter.get());
}

Draw::RectType Draw::ComputeRectType(const SkRect& rect, const SkPaint& paint,
                                     const SkMatrix& matrix, SkPoint* strokeSize) {
    return static_cast<RectType>(skia_rs_canvas_draw_compute_rect_type(
            to_rs(rect), static_cast<int32_t>(paint.getStyle()), paint.getStrokeWidth(),
            static_cast<int32_t>(paint.getStrokeJoin()), paint.getStrokeMiter(),
            paint.getPathEffect() != nullptr, paint.getMaskFilter() != nullptr,
            rs(&matrix), rs(strokeSize)));
}

void Draw::drawRect(const SkRect& prePaintRect, const SkPaint& paint,
                    const SkMatrix* paintMatrix, const SkRect* postPaintRect) const {
    SkDEBUGCODE(this->validate();)
    if (fRC->isEmpty()) { return; }
    SkTCopyOnFirstWrite<SkMatrix> matrix(fCTM);
    if (paintMatrix) { SkASSERT(postPaintRect); matrix.writable()->preConcat(*paintMatrix); }
    else             { SkASSERT(!postPaintRect); }

    const SkRect& paintRect = paintMatrix ? *postPaintRect : prePaintRect;
    DrawRectPlan plan = skia_rs_canvas_draw_compute_rect_plan(
            to_rs(prePaintRect), to_rs(paintRect), static_cast<int32_t>(paint.getStyle()),
            paint.getStrokeWidth(), static_cast<int32_t>(paint.getStrokeJoin()),
            paint.getStrokeMiter(), paint.getPathEffect() != nullptr,
            paint.getMaskFilter() != nullptr, rs(fCTM));
    if (plan.action == 0) { return; }
    if (plan.action == 1) {
        Draw draw(*this);
        draw.fCTM = matrix;
        draw.drawPath(SkPath::Rect(prePaintRect), paint, nullptr);
        return;
    }
    if (fRC->quickReject(from_rs(plan.bbox_ir))) { return; }

    SkRect devRect = from_rs(plan.dev_rect);
    SkAutoBlitterChoose blitterStorage(*this, matrix, paint, devRect);
    SkBlitter* blitter = blitterStorage.get();
    const bool aa = paint.isAntiAlias();
    switch (static_cast<RectType>(plan.rect_type)) {
        case RectType::kFill:
            (aa ? static_cast<void (*)(const SkRect&, const SkRasterClip&, SkBlitter*)>(SkScan::AntiFillRect)
                : static_cast<void (*)(const SkRect&, const SkRasterClip&, SkBlitter*)>(SkScan::FillRect))(devRect, *fRC, blitter);
            break;
        case RectType::kStroke: {
            SkPoint strokeSize = from_rs(plan.stroke_size);
            (aa ? static_cast<void (*)(const SkRect&, const SkPoint&, const SkRasterClip&, SkBlitter*)>(SkScan::AntiFrameRect)
                : static_cast<void (*)(const SkRect&, const SkPoint&, const SkRasterClip&, SkBlitter*)>(SkScan::FrameRect))(devRect, strokeSize, *fRC, blitter);
            break;
        }
        case RectType::kHair:
            (aa ? SkScan::AntiHairRect : SkScan::HairRect)(devRect, *fRC, blitter);
            break;
        default: SkDEBUGFAIL("bad rtype");
    }
}

bool DrawTreatAAStrokeAsHairline(SkScalar strokeWidth, const SkMatrix& matrix, SkScalar* coverage) {
    SkASSERT(strokeWidth > 0);
    return skia_rs_canvas_draw_treat_aa_stroke_as_hairline(strokeWidth, rs(&matrix), coverage);
}

void Draw::drawOval(const SkRect& oval, const SkPaint& paint) const {
    SkDEBUGCODE(this->validate();)
    if (!fRC->isEmpty()) { this->drawPath(SkPath::Oval(oval), paint, nullptr); }
}

void Draw::drawRRect(const SkRRect& rrect, const SkPaint& paint) const {
    SkDEBUGCODE(this->validate();)
    if (fRC->isEmpty()) { return; }
    SkScalar coverage;
    if (!skcpu::DrawTreatAsHairline(paint, *fCTM, &coverage) &&
        !paint.getPathEffect() && paint.getStyle() == SkPaint::kFill_Style &&
        paint.getMaskFilter() && this->drawRRectNinePatch(rrect, paint)) {
        return;
    }
    this->drawPath(SkPath::RRect(rrect), paint, nullptr);
}

bool Draw::drawRRectNinePatch(const SkRRect& rrect, const SkPaint& paint) const {
    SkASSERT(paint.getMaskFilter());
    if (auto rr = rrect.transform(*fCTM)) {
        SkAutoBlitterChoose blitter(*this, nullptr, paint, rrect.getBounds());
        const SkMaskFilterBase* mf = as_MFB(paint.getMaskFilter());
        if (rrect.getType() == SkRRect::kRect_Type) {
            SkRect devRect = rr->rect();
            return mf->filterRects(SkSpan(&devRect, 1), *fCTM, *fRC, blitter.get(), nullptr) ==
                   SkMaskFilterBase::FilterReturn::kTrue;
        }
        return mf->filterRRect(*rr, *fCTM, *fRC, blitter.get(), nullptr);
    }
    return false;
}

void Draw::drawDevPath(const SkPathRaw& raw, const SkPaint& paint, SkDrawCoverage drawCoverage,
                       SkBlitter* customBlitter, bool doFill) const {
    if (SkPathPriv::TooBigForMath(raw.bounds())) { return; }
    SkAutoBlitterChoose blitterStorage;
    SkBlitter* blitter = customBlitter
                                 ? customBlitter
                                 : blitterStorage.choose(*this, nullptr, paint, raw.bounds(), drawCoverage);
    if (paint.getMaskFilter() &&
        as_MFB(paint.getMaskFilter())->filterPath(
                raw, *fCTM, *fRC, blitter,
                doFill ? SkStrokeRec::kFill_InitStyle : SkStrokeRec::kHairline_InitStyle, nullptr)) {
        return;
    }
    using ScanProc = void (*)(const SkPathRaw&, const SkRasterClip&, SkBlitter*);
    static constexpr ScanProc kHairProcs[2][3] = {
        {SkScan::HairPath,     SkScan::HairRoundPath,     SkScan::HairSquarePath},
        {SkScan::AntiHairPath, SkScan::AntiHairRoundPath, SkScan::AntiHairSquarePath},
    };
    ScanProc proc = doFill ? (paint.isAntiAlias() ? static_cast<ScanProc>(SkScan::AntiFillPath)
                                                  : static_cast<ScanProc>(SkScan::FillPath))
                           : kHairProcs[paint.isAntiAlias()][static_cast<int>(paint.getStrokeCap())];
    proc(raw, *fRC, blitter);
}

static std::optional<SkPaint> modifyPaintForHairlines(const SkPaint& origPaint, const SkMatrix& matrix) {
    const auto bm = origPaint.asBlendMode();
    HairlinePaintPlan plan = skia_rs_canvas_draw_hairline_paint_plan(
            static_cast<int32_t>(origPaint.getStyle()), origPaint.getStrokeWidth(),
            origPaint.isAntiAlias(), origPaint.getAlpha(),
            bm && SkBlendMode_SupportsCoverageAsAlpha(bm.value()), rs(&matrix));
    if (!plan.modify) { return {}; }
    SkPaint paint(origPaint);
    paint.setStrokeWidth(0);
    if (plan.set_alpha) { paint.setAlpha(plan.new_alpha); }
    return paint;
}

void Draw::drawPath(const SkPath& origSrcPath, const SkPaint& origPaint,
                    const SkMatrix* prePathMatrix, SkDrawCoverage drawCoverage,
                    SkBlitter* customBlitter) const {
    SkDEBUGCODE(this->validate();)
    if (fRC->isEmpty()) { return; }
    std::optional<SkPaint> newPaint = modifyPaintForHairlines(origPaint, *fCTM);
    const SkPaint* paint = newPaint ? &*newPaint : &origPaint;

    SkPathBuilder builder;
    std::optional<SkPathRaw> raw;
    bool doFill = true;
    sk_sp<SkPathData> pdata;

    if (paint->getPathEffect() || paint->getStyle() != SkPaint::kFill_Style) {
        SkRect cullRect;
        const SkRect* cullRectPtr = this->computeConservativeLocalClipBounds(&cullRect) ? &cullRect : nullptr;
        std::optional<SkPath> prePathStorage;
        const SkPath* pathPtr = &origSrcPath;
        if (prePathMatrix) {
            if (!(prePathStorage = pathPtr->tryMakeTransform(*prePathMatrix))) { return; }
            pathPtr = &*prePathStorage;
        }
        doFill = skpathutils::FillPathWithPaint(*pathPtr, *paint, &builder, cullRectPtr, *fCTM);
        builder.transform(*fCTM);
        raw = SkPathPriv::Raw(builder, SkResolveConvexity::kYes);
    } else {
        SkMatrix matrix = *fCTM;
        if (prePathMatrix) { matrix.preConcat(*prePathMatrix); }
        if (matrix.isIdentity()) {
            raw = SkPathPriv::Raw(origSrcPath, SkResolveConvexity::kYes);
        } else {
            raw = SkPathPriv::Raw(origSrcPath, SkResolveConvexity::kNo);
            if (!raw || !(pdata = SkPathData::MakeTransform(*raw, matrix))) { return; }
            raw = pdata->raw(origSrcPath.getFillType(), SkResolveConvexity::kYes);
        }
    }
    if (!raw) { return; }
#if defined(SK_BUILD_FOR_FUZZER)
    if (raw->points().size() > 1000) { return; }
#endif
    this->drawDevPath(*raw, *paint, drawCoverage, customBlitter, doFill);
}

#ifdef SK_DEBUG
void Draw::validate() const {
    SkASSERT(fCTM && fRC);
    const SkIRect& cr = fRC->getBounds();
    SkASSERT(cr.isEmpty() || SkIRect::MakeWH(fDst.width(), fDst.height()).contains(cr));
}
#endif

static bool compute_mask_bounds(const SkRect& devPathBounds, const SkIRect& clipBounds,
                                const SkMaskFilter* filter, const SkMatrix* filterMatrix,
                                SkIRect* bounds) {
    SkASSERT(filter && filterMatrix);
    *bounds = from_rs(skia_rs_canvas_draw_mask_bounds_init(to_rs(devPathBounds)));
    SkIVector margin = {0, 0};
    SkMaskBuilder dstM;
    if (!as_MFB(filter)->filterMask(&dstM, SkMask(nullptr, *bounds, 0, SkMask::kA8_Format),
                                    *filterMatrix, &margin)) {
        return false;
    }
    return skia_rs_canvas_draw_trim_mask_bounds(rs(bounds), to_rs(clipBounds), margin.fX, margin.fY);
}

static void draw_into_mask(const SkMask& mask, SkPathRaw raw, SkStrokeRec::InitStyle style) {
    SkPixmap dst;
    if (!dst.reset(mask)) { return; }
    const float dx = -mask.fBounds.fLeft, dy = -mask.fBounds.fTop;
    const SkMatrix translate = SkMatrix::Translate(dx, dy);
    SkPaint paint;
    paint.setAntiAlias(true);
    SkBlitterSizedArena alloc;
    SkBlitter* blitter = SkChooseA8Blitter(dst, translate, paint, &alloc, SkDrawCoverage::kNo, nullptr);
    AutoSTArray<32, SkPoint> devPoints(raw.fPoints.size());
    translate.mapPoints(devPoints, raw.fPoints);
    raw.fPoints = devPoints;
    raw.fBounds = raw.fBounds.makeOffset(dx, dy);
    if (!raw.fBounds.isFinite()) { return; }
    const SkRasterClip clip(SkIRect::MakeWH(mask.fBounds.width(), mask.fBounds.height()));
    if (style == SkStrokeRec::kHairline_InitStyle) { SkScan::AntiHairPath(raw, clip, blitter); }
    else                                           { SkScan::AntiFillPath(raw, clip, blitter); }
}

bool DrawToMask(const SkPathRaw& devRaw, const SkIRect& clipBounds, const SkMaskFilter* filter,
                const SkMatrix* filterMatrix, SkMaskBuilder* dst,
                SkMaskBuilder::CreateMode mode, SkStrokeRec::InitStyle style) {
    SkASSERT(filter);
    if (devRaw.empty()) { return false; }
    if (SkMaskBuilder::kJustRenderImage_CreateMode != mode) {
        static const SkRect kInv = {SK_ScalarNegativeInfinity, SK_ScalarNegativeInfinity,
                                    SK_ScalarInfinity, SK_ScalarInfinity};
        if (!compute_mask_bounds(devRaw.isInverseFillType() ? kInv : devRaw.bounds(),
                                 clipBounds, filter, filterMatrix, &dst->bounds())) {
            return false;
        }
    }
    if (SkMaskBuilder::kComputeBoundsAndRenderImage_CreateMode == mode) {
        dst->format() = SkMask::kA8_Format;
        dst->rowBytes() = dst->fBounds.width();
        size_t size = dst->computeImageSize();
        if (size == 0) { return false; }
        dst->image() = SkMaskBuilder::AllocImage(size, SkMaskBuilder::kZeroInit_Alloc);
    }
    if (SkMaskBuilder::kJustComputeBounds_CreateMode != mode) { draw_into_mask(*dst, devRaw, style); }
    return true;
}

void Draw::drawDevicePoints(SkCanvas::PointMode mode, SkSpan<const SkPoint> points,
                            const SkPaint& paint, SkDevice* device) const {
    if (SkCanvas::kLines_PointMode == mode) { points = points.first(points.size() & ~1); }
    SkDEBUGCODE(this->validate();)
    if (points.empty() || fRC->isEmpty() || !SkIsFinite(&points[0].fX, points.size() * 2)) { return; }

    auto drawRectFn = [&](const SkRect& r, const SkPaint& p) {
        if (device) { device->drawRect(r, p); } else { this->drawRect(r, p); }
    };
    auto drawPathFn = [&](const SkPath& path, const SkPaint& p) {
        if (device) { device->drawPath(path, p); } else { this->drawPath(path, p, nullptr); }
    };

    switch (mode) {
        case SkCanvas::kPoints_PointMode: {
            SkPaint newPaint(paint);
            newPaint.setStyle(SkPaint::kFill_Style);
            float width = newPaint.getStrokeWidth(), radius = width / 2.f;
            if (newPaint.getStrokeCap() == SkPaint::kRound_Cap) {
                if (device) {
                    for (const auto& pt : points) {
                        device->drawOval({pt.fX - radius, pt.fY - radius, pt.fX + radius, pt.fY + radius}, newPaint);
                    }
                } else {
                    SkPath path = SkPath::Circle(0, 0, radius);
                    for (const auto& pt : points) {
                        SkMatrix m = SkMatrix::Translate(pt.fX, pt.fY);
                        this->drawPath(path, newPaint, &m);
                    }
                }
            } else {
                for (const auto& pt : points) {
                    drawRectFn({pt.fX - radius, pt.fY - radius, pt.fX - radius + width, pt.fY - radius + width}, newPaint);
                }
            }
            break;
        }
        case SkCanvas::kLines_PointMode:
            if (2 == points.size() && paint.getPathEffect()) {
                SkStrokeRec stroke(paint);
                SkPathEffectBase::PointData pointData;
                SkRect cullRect = SkRect::Make(fRC->getBounds());
                if (as_PEB(paint.getPathEffect())->asPoints(
                            &pointData, SkPath::Line(points[0], points[1]), stroke, *fCTM, &cullRect)) {
                    SkPaint newP(paint);
                    newP.setPathEffect(nullptr);
                    newP.setStyle(SkPaint::kFill_Style);
                    if (!pointData.fFirst.isEmpty()) { drawPathFn(pointData.fFirst, newP); }
                    if (!pointData.fLast.isEmpty())  { drawPathFn(pointData.fLast, newP); }
                    if (pointData.fSize.fX == pointData.fSize.fY) {
                        SkASSERT(pointData.fSize.fX == newP.getStrokeWidth() / 2.f);
                        newP.setStrokeCap((SkPathEffectBase::PointData::kCircles_PointFlag & pointData.fFlags)
                                                  ? SkPaint::kRound_Cap : SkPaint::kButt_Cap);
                        if (device) { device->drawPoints(SkCanvas::kPoints_PointMode, pointData.points(), newP); }
                        else        { this->drawDevicePoints(SkCanvas::kPoints_PointMode, pointData.points(), newP, device); }
                    } else {
                        SkASSERT(!(SkPathEffectBase::PointData::kCircles_PointFlag & pointData.fFlags));
                        for (const auto& pt : pointData.points()) {
                            drawRectFn({pt.fX - pointData.fSize.fX, pt.fY - pointData.fSize.fY,
                                        pt.fX + pointData.fSize.fX, pt.fY + pointData.fSize.fY}, newP);
                        }
                    }
                    break;
                }
            }
            [[fallthrough]];
        case SkCanvas::kPolygon_PointMode: {
            SkPaint p(paint);
            p.setStyle(SkPaint::kStroke_Style);
            const size_t inc = (SkCanvas::kLines_PointMode == mode) ? 2 : 1;
            for (size_t i = 0; i + 1 < points.size(); i += inc) {
                drawPathFn(SkPath::Line(points[i], points[i + 1]), p);
            }
            break;
        }
    }
}

// ============================================================================
// SkDraw_atlas.cpp
// ============================================================================

static void fill_rect(const SkMatrix& ctm, const SkRasterClip& rc, const SkRect& r, SkBlitter* blitter) {
    if (ctm.rectStaysRect()) {
        SkScan::FillRect(ctm.mapRect(r), rc, blitter);
        return;
    }
    SkPathRawShapes::Rect raw(r);
    ctm.mapPoints(raw.fStorage);
    if (auto bounds = SkRect::Bounds(raw.fStorage)) {
        raw.fBounds = *bounds;
        SkScan::FillPath(raw, rc, blitter);
    }
}

void Draw::drawAtlas(SkSpan<const SkRSXform> xform, SkSpan<const SkRect> textures,
                     SkSpan<const SkColor> colors, sk_sp<SkBlender> blender, const SkPaint& paint) {
    SkASSERT(xform.size() == textures.size() && (colors.empty() || xform.size() == colors.size()));
    sk_sp<SkShader> atlasShader = paint.refShader();
    if (!atlasShader || xform.empty()) { return; }

    SkSTArenaAlloc<256> alloc;
    SkPaint p(paint);
    p.setAntiAlias(false); p.setStyle(SkPaint::kFill_Style);
    p.setShader(nullptr); p.setMaskFilter(nullptr);

    auto transformShader = alloc.make<SkTransformShader>(*as_SB(atlasShader), fCTM->hasPerspective());
    SkRasterPipeline pipeline(&alloc);
    SkSurfaceProps props = SkSurfacePropsCopyOrDefault(fProps);
    SkStageRec rec = {&pipeline, &alloc, fDst.colorType(), fDst.colorSpace(), p.getColor4f(), props, SkRect::MakeEmpty()};
    if (!as_SB(transformShader)->appendRootStages(rec, SkMatrix::I())) { return; }

    SkRasterPipelineContexts::UniformColorCtx* uniformCtx = nullptr;
    SkColorSpaceXformSteps steps(sk_srgb_singleton(), kUnpremul_SkAlphaType, rec.fDstCS, kUnpremul_SkAlphaType);
    if (!colors.empty()) {
        uniformCtx = alloc.make<SkRasterPipelineContexts::UniformColorCtx>();
        rec.fPipeline->append(SkRasterPipelineOp::uniform_color_dst, uniformCtx);
        auto bm = as_BB(blender)->asBlendMode();
        if (!bm) { return; }
        SkBlendMode_AppendStages(*bm, rec.fPipeline);
    }

    bool isOpaque = colors.empty() && transformShader->isOpaque();
    if (p.getAlphaf() != 1) {
        rec.fPipeline->append(SkRasterPipelineOp::scale_1_float, alloc.make<float>(p.getAlphaf()));
        isOpaque = false;
    }

    auto blitter = SkCreateRasterPipelineBlitter(fDst, p, pipeline, isOpaque, &alloc, fRC->clipShader());
    if (!blitter) { return; }

    for (size_t i = 0; i < xform.size(); ++i) {
        if (!colors.empty()) {
            SkColor4f c4 = SkColor4f::FromColor(colors[i]);
            steps.apply(c4.vec());
            UniformColorRgba uc = skia_rs_canvas_draw_load_uniform_color(c4.premul().vec());
            memcpy(uniformCtx->rgba, uc.rgba_u16, sizeof(uc.rgba_u16));
            uniformCtx->r = uc.r; uniformCtx->g = uc.g; uniformCtx->b = uc.b; uniformCtx->a = uc.a;
        }
        AtlasQuadMatrix qm = skia_rs_canvas_draw_atlas_quad_matrix(to_rs(xform[i]), to_rs(textures[i]), rs(fCTM));
        if (!qm.invertible) { return; }
        if (transformShader->update(from_rs(qm.inv))) {
            fill_rect(from_rs(qm.mx), *fRC, textures[i], blitter);
        }
    }
}

// ============================================================================
// SkDraw_text.cpp
// ============================================================================

void Draw::paintMasks(SkZip<const SkGlyph*, SkPoint> accepted, const SkPaint& paint) const {
    SkSTArenaAlloc<kSkBlitterContextSize> alloc;
    SkBlitter* blitter = SkBlitter::Choose(
            fDst, *fCTM, paint, &alloc, SkDrawCoverage::kNo, fRC->clipShader(),
            SkSurfacePropsCopyOrDefault(fProps), SkRect::MakeEmpty());
    SkAAClipBlitterWrapper wrapper{*fRC, blitter};
    blitter = wrapper.getBlitter();

    auto draw_argb_mask = [&](const SkMask& mask) {
        SkBitmap bm;
        bm.installPixels(SkImageInfo::MakeN32Premul(mask.fBounds.size()),
                         const_cast<uint8_t*>(mask.fImage), mask.fRowBytes);
        bm.setImmutable();
        this->drawSprite(bm, mask.fBounds.x(), mask.fBounds.y(), paint);
    };

    if (fRC->isBW() && !fRC->isRect()) {
        for (auto [glyph, pos] : accepted) {
            if (!skia_rs_canvas_draw_check_glyph_position(to_rs(pos))) { continue; }
            SkMask mask = glyph->mask(pos);
            SkRegion::Cliperator clipper(fRC->bwRgn(), mask.fBounds);
            if (clipper.done()) { continue; }
            if (SkMask::kARGB32_Format == mask.fFormat) { draw_argb_mask(mask); }
            else { for (; !clipper.done(); clipper.next()) { blitter->blitMask(mask, clipper.rect()); } }
        }
    } else {
        SkIRect clipBounds = fRC->isBW() ? fRC->bwRgn().getBounds() : fRC->aaRgn().getBounds();
        for (auto [glyph, pos] : accepted) {
            if (!skia_rs_canvas_draw_check_glyph_position(to_rs(pos))) { continue; }
            SkMask mask = glyph->mask(pos);
            SkIRect storage;
            const SkIRect* bounds = &mask.fBounds;
            if (!clipBounds.containsNoEmptyCheck(mask.fBounds)) {
                if (!storage.intersect(mask.fBounds, clipBounds)) { continue; }
                bounds = &storage;
            }
            if (SkMask::kARGB32_Format == mask.fFormat) { draw_argb_mask(mask); }
            else                                        { blitter->blitMask(mask, *bounds); }
        }
    }
}

void Draw::drawGlyphRunList(SkCanvas* canvas, GlyphRunListPainter* glyphPainter,
                            const sktext::GlyphRunList& glyphRunList, const SkPaint& paint) const {
    SkDEBUGCODE(this->validate();)
    if (!fRC->isEmpty()) { glyphPainter->drawForBitmapDevice(canvas, this, glyphRunList, paint, *fCTM); }
}

}  // namespace skcpu

// ============================================================================
// SkDraw_vertices.cpp
// ============================================================================

std::optional<SkMatrix> texture_to_matrix(const VertState& state, const SkPoint verts[],
                                          const SkPoint texs[]) {
    SkPoint src[3] = {verts[state.f0], verts[state.f1], verts[state.f2]};
    SkPoint dst[3] = {texs[state.f0], texs[state.f1], texs[state.f2]};
    SkMatrix out;
    return skia_rs_canvas_draw_texture_to_matrix(rs(src), rs(dst), rs(&out))
                   ? std::optional<SkMatrix>(out) : std::nullopt;
}

static SkPMColor4f* convert_colors(const SkColor src[], int count, SkColorSpace* deviceCS,
                                   SkArenaAlloc* alloc, bool skipColorXform) {
    SkPMColor4f* dst = alloc->makeArray<SkPMColor4f>(count);
    SkImageInfo srcInfo = SkImageInfo::Make(count, 1, kBGRA_8888_SkColorType, kUnpremul_SkAlphaType, SkColorSpace::MakeSRGB());
    SkImageInfo dstInfo = SkImageInfo::Make(count, 1, kRGBA_F32_SkColorType, kPremul_SkAlphaType,
                                            skipColorXform ? nullptr : sk_ref_sp(deviceCS));
    SkAssertResult(SkConvertPixels(dstInfo, dst, 0, srcInfo, src, 0));
    return dst;
}

static void fill_triangle(const VertState& state, SkBlitter* blitter, const SkRasterClip& rc,
                          const SkPoint dev2[], const SkPoint3 dev3[]) {
    if (dev3) {
        ClippedTriangle2D c = skia_rs_canvas_draw_clip_triangle_3d(
                to_rs(dev3[state.f0]), to_rs(dev3[state.f1]), to_rs(dev3[state.f2]));
        if (c.count > 0) {
            SkASSERT(c.count == 3 || c.count == 4);
            SkPoint pts[4];
            for (int i = 0; i < c.count; ++i) { pts[i] = from_rs(c.pts[i]); }
            SkScan::FillTriangle(pts, rc, blitter);
            if (c.count == 4) { pts[1] = pts[2]; pts[2] = pts[3]; SkScan::FillTriangle(pts, rc, blitter); }
        }
    } else {
        SkPoint tmp[] = {dev2[state.f0], dev2[state.f1], dev2[state.f2]};
        SkScan::FillTriangle(tmp, rc, blitter);
    }
}

namespace skcpu {

void Draw::drawFixedVertices(const SkVertices* vertices, sk_sp<SkBlender> blender,
                             const SkPaint& paint, const SkMatrix& ctmInverse,
                             const SkPoint* dev2, const SkPoint3* dev3,
                             SkArenaAlloc* outerAlloc, bool skipColorXform) const {
    SkVerticesPriv info(vertices->priv());
    const int vertexCount = info.vertexCount(), indexCount = info.indexCount();
    const SkPoint *positions = info.positions(), *texCoords = info.texCoords();
    const uint16_t* indices = info.indices();
    const SkColor* colors = info.colors();
    SkShader* paintShader = paint.getShader();
    texCoords = paintShader ? (texCoords ? texCoords : positions) : nullptr;

    auto bm = as_BB(blender)->asBlendMode();
    VerticesBlendPlan bplan = skia_rs_canvas_draw_vertices_blend_simplify(
            bm.has_value(), bm ? static_cast<int32_t>(*bm) : -1, colors != nullptr);
    if (bplan.drop_colors)         { colors = nullptr; }
    if (bplan.drop_shader_and_tex) { texCoords = nullptr; paintShader = nullptr; }
    SkASSERT((texCoords != nullptr) == (paintShader != nullptr));

    const bool usePerspective = fCTM->hasPerspective();
    SkTriColorShader* triColorShader = nullptr;
    SkPMColor4f* dstColors = nullptr;
    if (colors) {
        dstColors = convert_colors(colors, vertexCount, fDst.colorSpace(), outerAlloc, skipColorXform);
        triColorShader = outerAlloc->make<SkTriColorShader>(
                skia_rs_canvas_draw_compute_is_opaque_colors(colors, vertexCount), usePerspective);
    }

    SkTransformShader* transformShader = nullptr;
    const SkMatrix* ctm = fCTM;
    if (texCoords && texCoords != positions) {
        paintShader = transformShader = outerAlloc->make<SkTransformShader>(*as_SB(paintShader), usePerspective);
        ctm = &SkMatrix::I();
    }

    sk_sp<SkShader> blenderShader = !colors ? sk_ref_sp(paintShader)
            : bplan.blender_is_dst ? sk_ref_sp(triColorShader)
            : SkShaders::Blend(blender, sk_ref_sp(triColorShader),
                               paintShader ? sk_ref_sp(paintShader)
                                           : SkShaders::Color(paint.getColor4f().makeOpaque(), nullptr));
    SkPaint finalPaint{paint};
    finalPaint.setShader(std::move(blenderShader));

    VertState state(vertexCount, indices, indexCount);
    VertState::Proc vertProc = state.chooseProc(info.mode());
    auto blitter = SkCreateRasterPipelineBlitter(
            fDst, finalPaint, *ctm, outerAlloc, fRC->clipShader(),
            SkSurfacePropsCopyOrDefault(fProps), SkRect::MakeEmpty());
    if (!blitter) { return; }
    while (vertProc(&state)) {
        if (triColorShader && !triColorShader->update(ctmInverse, positions, dstColors, state.f0, state.f1, state.f2)) {
            continue;
        }
        std::optional<SkMatrix> localM;
        if (!transformShader || ((localM = texture_to_matrix(state, positions, texCoords)) &&
                                 transformShader->update(SkMatrix::Concat(*localM, ctmInverse)))) {
            fill_triangle(state, blitter, *fRC, dev2, dev3);
        }
    }
}

void Draw::drawVertices(const SkVertices* vertices, sk_sp<SkBlender> blender,
                        const SkPaint& paint, bool skipColorXform) const {
    SkVerticesPriv info(vertices->priv());
    const size_t vertexCount = info.vertexCount(), indexCount = info.indexCount();
    if (skia_rs_canvas_draw_vertices_early_out(vertexCount, indexCount, fRC->isEmpty())) { return; }
    auto ctmInv = fCTM->invert();
    if (!ctmInv) { return; }

    constexpr size_t kOuterSize = sizeof(SkTriColorShader) + (2 * sizeof(SkPoint) + sizeof(SkColor4f)) * 16;
    SkSTArenaAlloc<kOuterSize> outerAlloc;
    SkPoint* dev2 = nullptr;
    SkPoint3* dev3 = nullptr;
    if (fCTM->hasPerspective()) {
        dev3 = outerAlloc.makeArray<SkPoint3>(vertexCount);
        fCTM->mapPointsToHomogeneous({dev3, vertexCount}, {info.positions(), vertexCount});
        if (!SkIsFinite(reinterpret_cast<const SkScalar*>(dev3), vertexCount * 3)) { return; }
    } else {
        dev2 = outerAlloc.makeArray<SkPoint>(vertexCount);
        fCTM->mapPoints({dev2, vertexCount}, {info.positions(), vertexCount});
        if (SkRect::BoundsOrEmpty({dev2, vertexCount}).isEmpty()) { return; }
    }
    this->drawFixedVertices(vertices, std::move(blender), paint, *ctmInv, dev2, dev3, &outerAlloc, skipColorXform);
}

}  // namespace skcpu
