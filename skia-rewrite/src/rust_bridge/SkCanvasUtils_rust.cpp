/*
 * Safe Rust bridge for:
 *   src/utils/SkNWayCanvas.cpp
 *   src/utils/SkNullCanvas.cpp
 *   src/utils/SkPaintFilterCanvas.cpp
 *   src/utils/SkCanvasStack.cpp
 *   src/utils/SkCanvasStateUtils.cpp
 * (Phase 1 Layer 5.3 skia-rs-canvas, GN target :skia / skia_utils_private).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkSurface.h"  // IWYU pragma: keep
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTypes.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTDArray.h"
#include "include/utils/SkCanvasStateUtils.h"
#include "include/utils/SkNWayCanvas.h"
#include "include/utils/SkNoDrawCanvas.h"
#include "include/utils/SkNullCanvas.h"
#include "include/utils/SkPaintFilterCanvas.h"
#include "src/core/SkCanvasPriv.h"
#include "src/core/SkDevice.h"
#include "src/core/SkWriter32.h"
#include "src/partition_alloc/raw_ptr_exclusion.h"
#include "src/rust_bridge/gen/skia_rs_canvas.h"
#include "src/utils/SkCanvasStack.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <iterator>
#include <optional>
#include <utility>

namespace sktext { class GlyphRunList; }
class SkData;
class SkDrawable;
class SkImage;
class SkPath;
class SkPicture;
class SkRRect;
class SkRegion;
class SkTextBlob;
class SkVertices;
enum class SkClipOp;
struct SkDrawShadowRec;

static_assert(sizeof(SkIPoint) == sizeof(IPoint));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkM44) == sizeof(M44));

namespace {
inline IPoint to_rs(const SkIPoint& p) { return {p.fX, p.fY}; }
inline IRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkIRect from_rs(const IRect& r) { return {r.left, r.top, r.right, r.bottom}; }
inline const M44* rs(const SkM44* m) { return reinterpret_cast<const M44*>(m); }
inline M44* rs(SkM44* m) { return reinterpret_cast<M44*>(m); }
}  // namespace

// ============================================================================
// SkNWayCanvas.cpp
// ============================================================================

SkNWayCanvas::SkNWayCanvas(int width, int height) : INHERITED(width, height) {}
SkNWayCanvas::~SkNWayCanvas() { this->removeAll(); }

void SkNWayCanvas::addCanvas(SkCanvas* canvas) {
    if (!fList.empty()) {
        SkASSERT(fList[0]->rootDevice() != this->rootDevice());
    }
    if (canvas) {
        *fList.append() = canvas;
    }
}

void SkNWayCanvas::removeCanvas(SkCanvas* canvas) {
    auto found = std::find(fList.begin(), fList.end(), canvas);
    if (found != fList.end()) {
        fList.removeShuffle(std::distance(fList.begin(), found));
    }
}

void SkNWayCanvas::removeAll() { fList.reset(); }

#define NWAY_FOR_EACH(call) do { for (SkCanvas* c : fList) { call; } } while (0)

void SkNWayCanvas::willSave() {
    NWAY_FOR_EACH(c->save());
    this->INHERITED::willSave();
}
SkCanvas::SaveLayerStrategy SkNWayCanvas::getSaveLayerStrategy(const SaveLayerRec& rec) {
    NWAY_FOR_EACH(c->saveLayer(rec));
    this->INHERITED::getSaveLayerStrategy(rec);
    return kNoLayer_SaveLayerStrategy;
}
bool SkNWayCanvas::onDoSaveBehind(const SkRect* bounds) {
    NWAY_FOR_EACH(SkCanvasPriv::SaveBehind(c, bounds));
    this->INHERITED::onDoSaveBehind(bounds);
    return false;
}
void SkNWayCanvas::willRestore() {
    NWAY_FOR_EACH(c->restore());
    this->INHERITED::willRestore();
}
void SkNWayCanvas::didConcat44(const SkM44& m) { NWAY_FOR_EACH(c->concat(m)); }
void SkNWayCanvas::didSetM44(const SkM44& m) { NWAY_FOR_EACH(c->setMatrix(m)); }
void SkNWayCanvas::didTranslate(SkScalar x, SkScalar y) { NWAY_FOR_EACH(c->translate(x, y)); }
void SkNWayCanvas::didScale(SkScalar x, SkScalar y) { NWAY_FOR_EACH(c->scale(x, y)); }

void SkNWayCanvas::onClipRect(const SkRect& rect, SkClipOp op, ClipEdgeStyle edgeStyle) {
    NWAY_FOR_EACH(c->clipRect(rect, op, kSoft_ClipEdgeStyle == edgeStyle));
    this->INHERITED::onClipRect(rect, op, edgeStyle);
}
void SkNWayCanvas::onClipRRect(const SkRRect& rrect, SkClipOp op, ClipEdgeStyle edgeStyle) {
    NWAY_FOR_EACH(c->clipRRect(rrect, op, kSoft_ClipEdgeStyle == edgeStyle));
    this->INHERITED::onClipRRect(rrect, op, edgeStyle);
}
void SkNWayCanvas::onClipPath(const SkPath& path, SkClipOp op, ClipEdgeStyle edgeStyle) {
    NWAY_FOR_EACH(c->clipPath(path, op, kSoft_ClipEdgeStyle == edgeStyle));
    this->INHERITED::onClipPath(path, op, edgeStyle);
}
void SkNWayCanvas::onClipShader(sk_sp<SkShader> sh, SkClipOp op) {
    NWAY_FOR_EACH(c->clipShader(sh, op));
    this->INHERITED::onClipShader(std::move(sh), op);
}
void SkNWayCanvas::onClipRegion(const SkRegion& deviceRgn, SkClipOp op) {
    NWAY_FOR_EACH(c->clipRegion(deviceRgn, op));
    this->INHERITED::onClipRegion(deviceRgn, op);
}
void SkNWayCanvas::onResetClip() {
    NWAY_FOR_EACH(SkCanvasPriv::ResetClip(c));
    this->INHERITED::onResetClip();
}

void SkNWayCanvas::onDrawPaint(const SkPaint& p) { NWAY_FOR_EACH(c->drawPaint(p)); }
void SkNWayCanvas::onDrawBehind(const SkPaint& p) { NWAY_FOR_EACH(SkCanvasPriv::DrawBehind(c, p)); }
void SkNWayCanvas::onDrawPoints(PointMode m, size_t n, const SkPoint pts[], const SkPaint& p) {
    NWAY_FOR_EACH(c->drawPoints(m, {pts, n}, p));
}
void SkNWayCanvas::onDrawRect(const SkRect& r, const SkPaint& p) { NWAY_FOR_EACH(c->drawRect(r, p)); }
void SkNWayCanvas::onDrawRegion(const SkRegion& r, const SkPaint& p) { NWAY_FOR_EACH(c->drawRegion(r, p)); }
void SkNWayCanvas::onDrawOval(const SkRect& r, const SkPaint& p) { NWAY_FOR_EACH(c->drawOval(r, p)); }
void SkNWayCanvas::onDrawArc(const SkRect& r, SkScalar start, SkScalar sweep, bool center, const SkPaint& p) {
    NWAY_FOR_EACH(c->drawArc(r, start, sweep, center, p));
}
void SkNWayCanvas::onDrawRRect(const SkRRect& rr, const SkPaint& p) { NWAY_FOR_EACH(c->drawRRect(rr, p)); }
void SkNWayCanvas::onDrawDRRect(const SkRRect& o, const SkRRect& i, const SkPaint& p) {
    NWAY_FOR_EACH(c->drawDRRect(o, i, p));
}
void SkNWayCanvas::onDrawPath(const SkPath& path, const SkPaint& p) { NWAY_FOR_EACH(c->drawPath(path, p)); }
void SkNWayCanvas::onDrawImage2(const SkImage* img, SkScalar x, SkScalar y,
                                const SkSamplingOptions& s, const SkPaint* p) {
    NWAY_FOR_EACH(c->drawImage(img, x, y, s, p));
}
void SkNWayCanvas::onDrawImageRect2(const SkImage* img, const SkRect& src, const SkRect& dst,
                                    const SkSamplingOptions& s, const SkPaint* p, SrcRectConstraint ct) {
    NWAY_FOR_EACH(c->drawImageRect(img, src, dst, s, p, ct));
}
void SkNWayCanvas::onDrawImageLattice2(const SkImage* img, const Lattice& l, const SkRect& dst,
                                       SkFilterMode f, const SkPaint* p) {
    NWAY_FOR_EACH(c->drawImageLattice(img, l, dst, f, p));
}
void SkNWayCanvas::onDrawAtlas2(const SkImage* img, const SkRSXform xform[], const SkRect tex[],
                                const SkColor colors[], int count, SkBlendMode bm,
                                const SkSamplingOptions& s, const SkRect* cull, const SkPaint* p) {
    NWAY_FOR_EACH(c->drawAtlas(img, {xform, (size_t)count}, {tex, (size_t)count},
                               {colors, colors ? (size_t)count : 0}, bm, s, cull, p));
}
void SkNWayCanvas::onDrawMesh(const SkMesh& m, sk_sp<SkBlender> b, const SkPaint& p) {
    NWAY_FOR_EACH(c->drawMesh(m, b, p));
}
void SkNWayCanvas::onDrawGlyphRunList(const sktext::GlyphRunList& l, const SkPaint& p) {
    NWAY_FOR_EACH(c->onDrawGlyphRunList(l, p));
}
void SkNWayCanvas::onDrawTextBlob(const SkTextBlob* b, SkScalar x, SkScalar y, const SkPaint& p) {
    NWAY_FOR_EACH(c->drawTextBlob(b, x, y, p));
}
void SkNWayCanvas::onDrawSlug(const sktext::gpu::Slug* s, const SkPaint& p) {
    NWAY_FOR_EACH(c->drawSlug(s, p));
}
void SkNWayCanvas::onDrawPicture(const SkPicture* pic, const SkMatrix* m, const SkPaint* p) {
    NWAY_FOR_EACH(c->drawPicture(pic, m, p));
}
void SkNWayCanvas::onDrawDrawable(SkDrawable* d, const SkMatrix* m) {
    NWAY_FOR_EACH(c->drawDrawable(d, m));
}
void SkNWayCanvas::onDrawVerticesObject(const SkVertices* v, SkBlendMode bm, const SkPaint& p) {
    NWAY_FOR_EACH(c->drawVertices(v, bm, p));
}
void SkNWayCanvas::onDrawPatch(const SkPoint cubics[12], const SkColor colors[4],
                               const SkPoint texCoords[4], SkBlendMode bm, const SkPaint& p) {
    NWAY_FOR_EACH(c->drawPatch(cubics, colors, texCoords, bm, p));
}
void SkNWayCanvas::onDrawShadowRec(const SkPath& path, const SkDrawShadowRec& rec) {
    NWAY_FOR_EACH(c->private_draw_shadow_rec(path, rec));
}
void SkNWayCanvas::onDrawAnnotation(const SkRect& r, const char key[], SkData* d) {
    NWAY_FOR_EACH(c->drawAnnotation(r, key, d));
}
void SkNWayCanvas::onDrawEdgeAAQuad(const SkRect& r, const SkPoint clip[4], QuadAAFlags aa,
                                    const SkColor4f& color, SkBlendMode mode) {
    NWAY_FOR_EACH(c->experimental_DrawEdgeAAQuad(r, clip, aa, color, mode));
}
void SkNWayCanvas::onDrawEdgeAAImageSet2(const ImageSetEntry set[], int count,
                                         const SkPoint dstClips[], const SkMatrix preViewMatrices[],
                                         const SkSamplingOptions& s, const SkPaint* p,
                                         SrcRectConstraint ct) {
    NWAY_FOR_EACH(c->experimental_DrawEdgeAAImageSet(
            set, count, dstClips, preViewMatrices, s, p, ct));
}
#undef NWAY_FOR_EACH

// ============================================================================
// SkNullCanvas.cpp
// ============================================================================

std::unique_ptr<SkCanvas> SkMakeNullCanvas() {
    return std::unique_ptr<SkCanvas>(new SkNWayCanvas(0, 0));
}

// ============================================================================
// SkPaintFilterCanvas.cpp
// ============================================================================

class SkPaintFilterCanvas::AutoPaintFilter {
public:
    SK_ONLY_STACK_ALLOCATABLE;
    AutoPaintFilter(const SkPaintFilterCanvas* canvas, const SkPaint* paint)
            : fPaint(paint ? *paint : SkPaint()) {
        fShouldDraw = canvas->onFilter(fPaint);
    }
    AutoPaintFilter(const SkPaintFilterCanvas* canvas, const SkPaint& paint)
            : AutoPaintFilter(canvas, &paint) {}
    const SkPaint& paint() const { return fPaint; }
    bool shouldDraw() const { return fShouldDraw; }
private:
    SkPaint fPaint;
    bool fShouldDraw;
};

SkPaintFilterCanvas::SkPaintFilterCanvas(SkCanvas* canvas)
        : SkCanvasVirtualEnforcer<SkNWayCanvas>(canvas->imageInfo().width(),
                                                canvas->imageInfo().height()) {
    this->clipRect(SkRect::Make(canvas->getDeviceClipBounds()));
    this->setMatrix(canvas->getLocalToDevice());
    this->addCanvas(canvas);
}

#define FILTER_AND_CALL(paintArg, call)            \
    do {                                           \
        AutoPaintFilter apf(this, paintArg);       \
        if (apf.shouldDraw()) { this->SkNWayCanvas::call; } \
    } while (0)

void SkPaintFilterCanvas::onDrawPaint(const SkPaint& p) { FILTER_AND_CALL(p, onDrawPaint(apf.paint())); }
void SkPaintFilterCanvas::onDrawBehind(const SkPaint& p) { FILTER_AND_CALL(p, onDrawBehind(apf.paint())); }
void SkPaintFilterCanvas::onDrawPoints(PointMode m, size_t n, const SkPoint pts[], const SkPaint& p) {
    FILTER_AND_CALL(p, onDrawPoints(m, n, pts, apf.paint()));
}
void SkPaintFilterCanvas::onDrawRect(const SkRect& r, const SkPaint& p) { FILTER_AND_CALL(p, onDrawRect(r, apf.paint())); }
void SkPaintFilterCanvas::onDrawRRect(const SkRRect& rr, const SkPaint& p) { FILTER_AND_CALL(p, onDrawRRect(rr, apf.paint())); }
void SkPaintFilterCanvas::onDrawDRRect(const SkRRect& o, const SkRRect& i, const SkPaint& p) {
    FILTER_AND_CALL(p, onDrawDRRect(o, i, apf.paint()));
}
void SkPaintFilterCanvas::onDrawRegion(const SkRegion& r, const SkPaint& p) { FILTER_AND_CALL(p, onDrawRegion(r, apf.paint())); }
void SkPaintFilterCanvas::onDrawOval(const SkRect& r, const SkPaint& p) { FILTER_AND_CALL(p, onDrawOval(r, apf.paint())); }
void SkPaintFilterCanvas::onDrawArc(const SkRect& r, SkScalar st, SkScalar sw, bool c, const SkPaint& p) {
    FILTER_AND_CALL(p, onDrawArc(r, st, sw, c, apf.paint()));
}
void SkPaintFilterCanvas::onDrawPath(const SkPath& path, const SkPaint& p) { FILTER_AND_CALL(p, onDrawPath(path, apf.paint())); }
void SkPaintFilterCanvas::onDrawImage2(const SkImage* img, SkScalar x, SkScalar y,
                                       const SkSamplingOptions& s, const SkPaint* p) {
    FILTER_AND_CALL(p, onDrawImage2(img, x, y, s, &apf.paint()));
}
void SkPaintFilterCanvas::onDrawImageRect2(const SkImage* img, const SkRect& src, const SkRect& dst,
                                           const SkSamplingOptions& s, const SkPaint* p, SrcRectConstraint ct) {
    FILTER_AND_CALL(p, onDrawImageRect2(img, src, dst, s, &apf.paint(), ct));
}
void SkPaintFilterCanvas::onDrawImageLattice2(const SkImage* img, const Lattice& l, const SkRect& dst,
                                              SkFilterMode f, const SkPaint* p) {
    FILTER_AND_CALL(p, onDrawImageLattice2(img, l, dst, f, &apf.paint()));
}
void SkPaintFilterCanvas::onDrawVerticesObject(const SkVertices* v, SkBlendMode bm, const SkPaint& p) {
    FILTER_AND_CALL(p, onDrawVerticesObject(v, bm, apf.paint()));
}
void SkPaintFilterCanvas::onDrawPatch(const SkPoint cubics[12], const SkColor colors[4],
                                      const SkPoint texCoords[4], SkBlendMode bm, const SkPaint& p) {
    FILTER_AND_CALL(p, onDrawPatch(cubics, colors, texCoords, bm, apf.paint()));
}
void SkPaintFilterCanvas::onDrawDrawable(SkDrawable* d, const SkMatrix* m) {
    FILTER_AND_CALL(nullptr, onDrawDrawable(d, m));
}
void SkPaintFilterCanvas::onDrawGlyphRunList(const sktext::GlyphRunList& l, const SkPaint& p) {
    FILTER_AND_CALL(p, onDrawGlyphRunList(l, apf.paint()));
}
void SkPaintFilterCanvas::onDrawTextBlob(const SkTextBlob* b, SkScalar x, SkScalar y, const SkPaint& p) {
    FILTER_AND_CALL(p, onDrawTextBlob(b, x, y, apf.paint()));
}
void SkPaintFilterCanvas::onDrawAtlas2(const SkImage* img, const SkRSXform xf[], const SkRect tex[],
                                       const SkColor colors[], int count, SkBlendMode bm,
                                       const SkSamplingOptions& s, const SkRect* cull, const SkPaint* p) {
    FILTER_AND_CALL(p, onDrawAtlas2(img, xf, tex, colors, count, bm, s, cull, &apf.paint()));
}
void SkPaintFilterCanvas::onDrawEdgeAAImageSet2(const ImageSetEntry set[], int count,
                                                const SkPoint dstClips[], const SkMatrix preView[],
                                                const SkSamplingOptions& s, const SkPaint* p,
                                                SrcRectConstraint ct) {
    FILTER_AND_CALL(p, onDrawEdgeAAImageSet2(set, count, dstClips, preView, s, &apf.paint(), ct));
}
#undef FILTER_AND_CALL

void SkPaintFilterCanvas::onDrawPicture(const SkPicture* picture, const SkMatrix* m,
                                        const SkPaint* originalPaint) {
    AutoPaintFilter apf(this, originalPaint);
    if (apf.shouldDraw()) {
        const SkPaint* newPaint = &apf.paint();
        if (originalPaint == nullptr) {
            auto bm = newPaint->asBlendMode();
            if (skia_rs_canvas_paint_filter_can_restore_null(
                        newPaint->getAlphaf(), newPaint->getColorFilter() != nullptr,
                        newPaint->getImageFilter() != nullptr, bm.has_value(),
                        bm.has_value() ? static_cast<int32_t>(*bm) : -1)) {
                newPaint = nullptr;
            }
        }
        this->SkNWayCanvas::onDrawPicture(picture, m, newPaint);
    }
}

void SkPaintFilterCanvas::onDrawAnnotation(const SkRect& rect, const char key[], SkData* value) {
    this->SkNWayCanvas::onDrawAnnotation(rect, key, value);
}
void SkPaintFilterCanvas::onDrawShadowRec(const SkPath& path, const SkDrawShadowRec& rec) {
    this->SkNWayCanvas::onDrawShadowRec(path, rec);
}
void SkPaintFilterCanvas::onDrawEdgeAAQuad(const SkRect& rect, const SkPoint clip[4],
                                           QuadAAFlags aa, const SkColor4f& color, SkBlendMode mode) {
    SkPaint paint;
    paint.setColor(color);
    paint.setBlendMode(mode);
    AutoPaintFilter apf(this, paint);
    if (apf.shouldDraw()) {
        this->SkNWayCanvas::onDrawEdgeAAQuad(rect, clip, aa, apf.paint().getColor4f(),
                                             apf.paint().getBlendMode_or(SkBlendMode::kSrcOver));
    }
}

sk_sp<SkSurface> SkPaintFilterCanvas::onNewSurface(const SkImageInfo& info, const SkSurfaceProps& props) {
    return this->proxy()->makeSurface(info, &props);
}
bool SkPaintFilterCanvas::onPeekPixels(SkPixmap* pixmap) { return this->proxy()->peekPixels(pixmap); }
bool SkPaintFilterCanvas::onAccessTopLayerPixels(SkPixmap* pixmap) {
    SkImageInfo info;
    size_t rowBytes;
    void* addr = this->proxy()->accessTopLayerPixels(&info, &rowBytes);
    if (!addr) { return false; }
    pixmap->reset(info, addr, rowBytes);
    return true;
}
SkImageInfo SkPaintFilterCanvas::onImageInfo() const { return this->proxy()->imageInfo(); }
bool SkPaintFilterCanvas::onGetProps(SkSurfaceProps* props, bool top) const {
    if (props) { *props = top ? this->proxy()->getTopProps() : this->proxy()->getBaseProps(); }
    return true;
}

// ============================================================================
// SkCanvasStack.cpp
// ============================================================================

SkCanvasStack::SkCanvasStack(int width, int height) : INHERITED(width, height) {}
SkCanvasStack::~SkCanvasStack() { this->removeAll(); }

void SkCanvasStack::pushCanvas(std::unique_ptr<SkCanvas> canvas, const SkIPoint& origin) {
    if (canvas) {
        const SkIRect canvasBounds = SkIRect::MakeSize(canvas->getBaseLayerSize());
        this->INHERITED::addCanvas(canvas.get());

        CanvasData* data = &fCanvasData.push_back();
        data->origin = origin;
        data->requiredClip.setRect(canvasBounds);
        data->ownedCanvas = std::move(canvas);

        for (int i = fList.size() - 1; i > 0; --i) {
            SkIRect localBounds = from_rs(skia_rs_canvas_stack_local_subtract_bounds(
                    to_rs(canvasBounds), to_rs(origin), to_rs(fCanvasData[i - 1].origin)));
            fCanvasData[i - 1].requiredClip.op(localBounds, SkRegion::kDifference_Op);
            fList[i - 1]->clipRegion(fCanvasData[i - 1].requiredClip);
        }
    }
    SkASSERT(fList.size() == fCanvasData.size());
}

void SkCanvasStack::removeAll() {
    this->INHERITED::removeAll();
    fCanvasData.clear();
}

void SkCanvasStack::clipToZOrderedBounds() {
    SkASSERT(fList.size() == fCanvasData.size());
    for (int i = 0; i < fList.size(); ++i) {
        fList[i]->clipRegion(fCanvasData[i].requiredClip);
    }
}

void SkCanvasStack::didSetM44(const SkM44& mx) {
    SkASSERT(fList.size() == fCanvasData.size());
    for (int i = 0; i < fList.size(); ++i) {
        SkM44 layerMx;
        skia_rs_canvas_stack_layer_matrix(to_rs(fCanvasData[i].origin), rs(&mx), rs(&layerMx));
        fList[i]->setMatrix(layerMx);
    }
    this->SkCanvas::didSetM44(mx);
}

void SkCanvasStack::onClipRect(const SkRect& r, SkClipOp op, ClipEdgeStyle edgeStyle) {
    this->INHERITED::onClipRect(r, op, edgeStyle);
    this->clipToZOrderedBounds();
}
void SkCanvasStack::onClipRRect(const SkRRect& rr, SkClipOp op, ClipEdgeStyle edgeStyle) {
    this->INHERITED::onClipRRect(rr, op, edgeStyle);
    this->clipToZOrderedBounds();
}
void SkCanvasStack::onClipPath(const SkPath& p, SkClipOp op, ClipEdgeStyle edgeStyle) {
    this->INHERITED::onClipPath(p, op, edgeStyle);
    this->clipToZOrderedBounds();
}
void SkCanvasStack::onClipShader(sk_sp<SkShader> cs, SkClipOp op) {
    this->INHERITED::onClipShader(std::move(cs), op);
}
void SkCanvasStack::onClipRegion(const SkRegion& deviceRgn, SkClipOp op) {
    SkASSERT(fList.size() == fCanvasData.size());
    for (int i = 0; i < fList.size(); ++i) {
        SkRegion tempRegion;
        deviceRgn.translate(-fCanvasData[i].origin.x(), -fCanvasData[i].origin.y(), &tempRegion);
        tempRegion.op(fCanvasData[i].requiredClip, SkRegion::kIntersect_Op);
        fList[i]->clipRegion(tempRegion, op);
    }
    this->SkCanvas::onClipRegion(deviceRgn, op);
}

// ============================================================================
// SkCanvasStateUtils.cpp (Stable C ABI)
// ============================================================================

enum RasterConfigs { kUnknown_RasterConfig = 0, kRGB_565_RasterConfig = 1, kARGB_8888_RasterConfig = 2 };
typedef int32_t RasterConfig;
enum CanvasBackends { kUnknown_CanvasBackend = 0, kRaster_CanvasBackend = 1, kGPU_CanvasBackend = 2, kPDF_CanvasBackend = 3 };
typedef int32_t CanvasBackend;

struct ClipRect { int32_t left, top, right, bottom; };
static_assert(sizeof(ClipRect) == sizeof(IRect));

struct SkMCState {
    std::array<float, 9> matrix;
    int32_t clipRectCount;
    RAW_PTR_EXCLUSION ClipRect* clipRects;
};

struct SkCanvasLayerState {
    CanvasBackend type;
    int32_t x, y, width, height;
    SkMCState mcState;
    union {
        struct {
            RasterConfig config;
            uint64_t rowBytes;
            RAW_PTR_EXCLUSION void* pixels;
        } raster;
        struct {
            int32_t textureID;
        } gpu;
    };
};

class SkCanvasState {
public:
    SkCanvasState(int32_t version, SkCanvas* canvas) {
        SkASSERT(canvas);
        this->version = version;
        width = canvas->getBaseLayerSize().width();
        height = canvas->getBaseLayerSize().height();
    }
    int32_t version, width, height, alignmentPadding;
};

class SkCanvasState_v1 : public SkCanvasState {
public:
    static const int32_t kVersion = 1;
    SkCanvasState_v1(SkCanvas* canvas) : INHERITED(kVersion, canvas) {
        layerCount = 0; layers = nullptr;
        mcState.clipRectCount = 0; mcState.clipRects = nullptr;
        originalCanvas = canvas;
    }
    ~SkCanvasState_v1() {
        for (int i = 0; i < layerCount; ++i) {
            if (layers[i].mcState.clipRectCount > 0) { sk_free(layers[i].mcState.clipRects); }
        }
        if (mcState.clipRectCount > 0) { sk_free(mcState.clipRects); }
        sk_free(layers);
    }
    SkMCState mcState;
    int32_t layerCount;
    RAW_PTR_EXCLUSION SkCanvasLayerState* layers;
private:
    RAW_PTR_EXCLUSION SkCanvas* originalCanvas;
    using INHERITED = SkCanvasState;
};

static void setup_MC_state(SkMCState* state, const SkMatrix& matrix, const SkIRect& clip) {
    state->clipRectCount = 0;
    for (int i = 0; i < 9; i++) { state->matrix[i] = matrix.get(i); }
    if (!clip.isEmpty()) {
        state->clipRectCount = 1;
        state->clipRects = (ClipRect*)sk_malloc_throw(sizeof(ClipRect));
        *state->clipRects = {clip.fLeft, clip.fTop, clip.fRight, clip.fBottom};
    }
}

SkCanvasState* SkCanvasStateUtils::CaptureCanvasState(SkCanvas* canvas) {
    SkASSERT(canvas);
    if (canvas->androidFramework_isClipAA()) { return nullptr; }

    auto canvasState = std::make_unique<SkCanvasState_v1>(canvas);
    setup_MC_state(&canvasState->mcState, canvas->getTotalMatrix(), canvas->getDeviceClipBounds());

    SkDevice* device = canvas->topDevice();
    SkASSERT(device);
    SkPixmap pmap;
    if (!device->accessPixels(&pmap) || 0 == pmap.width() || 0 == pmap.height() ||
        !device->isPixelAlignedToGlobal()) {
        return nullptr;
    }

    RasterConfig rc = skia_rs_canvas_state_color_to_raster_config(
            static_cast<int32_t>(pmap.colorType()), static_cast<int32_t>(kN32_SkColorType));
    if (rc == kUnknown_RasterConfig) { return nullptr; }

    SkIPoint origin = device->getOrigin();
    SkSWriter32<sizeof(SkCanvasLayerState)> layerWriter;
    auto* layerState = (SkCanvasLayerState*)layerWriter.reserve(sizeof(SkCanvasLayerState));
    layerState->type = kRaster_CanvasBackend;
    layerState->x = origin.x();
    layerState->y = origin.y();
    layerState->width = pmap.width();
    layerState->height = pmap.height();
    layerState->raster.config = rc;
    layerState->raster.rowBytes = pmap.rowBytes();
    layerState->raster.pixels = pmap.writable_addr();
    setup_MC_state(&layerState->mcState, device->localToDevice(), device->devClipBounds());

    SkASSERT(layerWriter.bytesWritten() == sizeof(SkCanvasLayerState));
    canvasState->layerCount = 1;
    canvasState->layers = (SkCanvasLayerState*)sk_malloc_throw(layerWriter.bytesWritten());
    layerWriter.flatten(canvasState->layers);
    return canvasState.release();
}

static void setup_canvas_from_MC_state(const SkMCState& state, SkCanvas* canvas) {
    SkMatrix matrix;
    for (int i = 0; i < 9; i++) { matrix.set(i, state.matrix[i]); }
    SkIRect bounds = from_rs(skia_rs_canvas_state_union_clip_rects(
            reinterpret_cast<const IRect*>(state.clipRects), state.clipRectCount));
    canvas->clipRect(SkRect::Make(bounds));
    canvas->concat(matrix);
}

static std::unique_ptr<SkCanvas> make_canvas_from_canvas_layer(const SkCanvasLayerState& ls) {
    SkASSERT(kRaster_CanvasBackend == ls.type);
    SkColorType ct = static_cast<SkColorType>(skia_rs_canvas_state_raster_config_to_color(
            ls.raster.config, static_cast<int32_t>(kN32_SkColorType)));
    if (ct == kUnknown_SkColorType) { return nullptr; }

    SkBitmap bitmap;
    bitmap.installPixels(SkImageInfo::Make(ls.width, ls.height, ct, kPremul_SkAlphaType),
                         ls.raster.pixels, (size_t)ls.raster.rowBytes);
    SkASSERT(!bitmap.empty() && !bitmap.isNull());
    auto canvas = std::make_unique<SkCanvas>(bitmap);
    setup_canvas_from_MC_state(ls.mcState, canvas.get());
    return canvas;
}

std::unique_ptr<SkCanvas> SkCanvasStateUtils::MakeFromCanvasState(const SkCanvasState* state) {
    SkASSERT(state && SkCanvasState_v1::kVersion == state->version);
    const auto* state_v1 = static_cast<const SkCanvasState_v1*>(state);
    if (state_v1->layerCount < 1) { return nullptr; }

    auto canvas = std::make_unique<SkCanvasStack>(state->width, state->height);
    setup_canvas_from_MC_state(state_v1->mcState, canvas.get());
    for (int i = state_v1->layerCount - 1; i >= 0; --i) {
        auto canvasLayer = make_canvas_from_canvas_layer(state_v1->layers[i]);
        if (!canvasLayer) { return nullptr; }
        canvas->pushCanvas(std::move(canvasLayer),
                           SkIPoint::Make(state_v1->layers[i].x, state_v1->layers[i].y));
    }
    return canvas;
}

void SkCanvasStateUtils::ReleaseCanvasState(SkCanvasState* state) {
    SkASSERT(!state || SkCanvasState_v1::kVersion == state->version);
    delete static_cast<SkCanvasState_v1*>(state);
}
