/*
 * Safe Rust bridge for:
 *   src/core/SkDevice.cpp
 *   src/core/SkBitmapDevice.cpp
 *   src/core/SkClipStackDevice.cpp
 *   src/image/SkTiledImageUtils.cpp
 * (Phase 1 Layer 5.3 skia-rs-canvas, GN target :core).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlender.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPixelRef.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkRasterHandleAllocator.h"
#include "include/core/SkRegion.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSpan.h"
#include "include/core/SkSurface.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTiledImageUtils.h"
#include "include/core/SkTypes.h"
#include "include/core/SkVertices.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/Slug.h"  // IWYU pragma: keep
#include "src/core/SkBitmapDevice.h"
#include "src/core/SkCanvasPriv.h"
#include "src/core/SkClipStackDevice.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkDevice.h"
#include "src/core/SkDraw.h"
#include "src/core/SkEnumerate.h"
#include "src/core/SkImageFilterTypes.h"
#include "src/core/SkImageFilter_Base.h"
#include "src/core/SkLatticeIter.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkMemset.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkSpecialImage.h"
#include "src/cpu/Recorder.h"
#include "src/image/SkImage_Base.h"
#include "src/image/SkImage_Picture.h"
#include "src/image/SkImage_Raster.h"
#include "src/rust_bridge/gen/skia_rs_canvas.h"
#include "src/shaders/SkImageShader.h"
#include "src/text/GlyphRun.h"
#include "src/utils/SkPatchUtils.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <utility>

static_assert(sizeof(SkM44) == sizeof(M44));
static_assert(sizeof(SkMatrix) == sizeof(Matrix));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkIPoint) == sizeof(IPoint));
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));

namespace {
#ifndef SKIA_RS_U_const_M44_anonymous_rs_const_SkM44_8876c4
#define SKIA_RS_U_const_M44_anonymous_rs_const_SkM44_8876c4
inline const M44* rs(const SkM44* m) { return reinterpret_cast<const M44*>(m); }
#endif
inline M44* rs(SkM44* m) { return reinterpret_cast<M44*>(m); }
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
#define SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
inline const Matrix* rs(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
#ifndef SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
#define SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
inline const Rect* rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
inline const SkiaRsPoint* rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_396955
inline SkiaRsPoint* rs(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
#endif
#ifndef SKIA_RS_U_IRect_anonymous_to_rs_const_SkIRect_fe1d8f
#define SKIA_RS_U_IRect_anonymous_to_rs_const_SkIRect_fe1d8f
inline IRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_Rect_anonymous_to_rs_const_SkRect_766e68
#define SKIA_RS_U_Rect_anonymous_to_rs_const_SkRect_766e68
inline Rect to_rs(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
inline IPoint to_rs(const SkIPoint& p) { return {p.fX, p.fY}; }
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
#define SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
inline SkIRect from_rs(const IRect& r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_from_rs_const_Rect_6fb8e0
#define SKIA_RS_U_SkRect_anonymous_from_rs_const_Rect_6fb8e0
inline SkRect from_rs(const Rect& r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
inline SkIPoint from_rs(const IPoint& p) { return {p.x, p.y}; }
inline SkM44 from_rs(const M44& m) { SkM44 o; memcpy(static_cast<void*>(&o), &m, sizeof(o)); return o; }
#ifndef SKIA_RS_U_SkMatrix_anonymous_from_rs_const_Matrix_5fec17
#define SKIA_RS_U_SkMatrix_anonymous_from_rs_const_Matrix_5fec17
inline SkMatrix from_rs(const Matrix& m) { SkMatrix o; memcpy(static_cast<void*>(&o), &m, sizeof(o)); return o; }
#endif
}  // namespace

// ============================================================================
// SkDevice.cpp
// ============================================================================

SkDevice::SkDevice(const SkImageInfo& info, const SkSurfaceProps& surfaceProps)
        : fInfo(info), fSurfaceProps(surfaceProps) {
    fDeviceToGlobal.setIdentity();
    fGlobalToDevice.setIdentity();
}

void SkDevice::setDeviceCoordinateSystem(const SkM44& deviceToGlobal, const SkM44& globalToDevice,
                                         const SkM44& localToDevice, int bufferOriginX, int bufferOriginY) {
    DeviceCoordSystem res = skia_rs_canvas_device_set_coord_system(
            rs(&deviceToGlobal), rs(&globalToDevice), rs(&localToDevice), bufferOriginX, bufferOriginY);
    fDeviceToGlobal = from_rs(res.device_to_global);
    fGlobalToDevice = from_rs(res.global_to_device);
    fLocalToDevice = from_rs(res.local_to_device);
    fLocalToDevice33 = from_rs(res.local_to_device_33);
    fLocalToDeviceDirty = true;
}

void SkDevice::setGlobalCTM(const SkM44& ctm) {
    DeviceGlobalCtmResult res = skia_rs_canvas_device_set_global_ctm(rs(&ctm), rs(&fGlobalToDevice));
    fLocalToDevice = from_rs(res.local_to_device);
    fLocalToDevice33 = from_rs(res.local_to_device_33);
    fLocalToDeviceDirty = true;
}

bool SkDevice::isPixelAlignedToGlobal() const { return skia_rs_canvas_device_is_pixel_aligned(rs(&fDeviceToGlobal)); }
SkIPoint SkDevice::getOrigin() const {
    SkASSERT(this->isPixelAlignedToGlobal());
    return from_rs(skia_rs_canvas_device_get_origin(rs(&fDeviceToGlobal)));
}
SkM44 SkDevice::getRelativeTransform(const SkDevice& dstDevice) const {
    SkM44 out;
    skia_rs_canvas_device_get_relative_transform(rs(&fDeviceToGlobal), rs(&dstDevice.fGlobalToDevice), rs(&out));
    return out;
}

void SkDevice::drawRegion(const SkRegion& region, const SkPaint& paint) {
    const SkMatrix& l2d = this->localToDevice();
    if (skia_rs_canvas_device_draw_region_needs_path(
                rs(&l2d), static_cast<int32_t>(paint.getStyle()),
                paint.getMaskFilter() != nullptr, paint.getPathEffect() != nullptr, paint.isAntiAlias())) {
        SkPathBuilder builder;
        region.addBoundaryPath(&builder);
        builder.setIsVolatile(true);
        return this->drawPath(builder.detach(), paint);
    }
    for (SkRegion::Iterator it(region); !it.done(); it.next()) {
        this->drawRect(SkRect::Make(it.rect()), paint);
    }
}

void SkDevice::drawArc(const SkArc& arc, const SkPaint& paint) {
    this->drawPath(SkPathPriv::CreateDrawArcPath(
            arc, SkPaint::kFill_Style == paint.getStyle() && !paint.getPathEffect()), paint);
}

void SkDevice::drawDRRect(const SkRRect& outer, const SkRRect& inner, const SkPaint& paint) {
    SkPathBuilder builder;
    builder.addRRect(outer);
    builder.addRRect(inner);
    builder.setFillType(SkPathFillType::kEvenOdd);
    builder.setIsVolatile(true);
    this->drawPath(builder.detach(), paint);
}

void SkDevice::drawPatch(const SkPoint cubics[12], const SkColor colors[4],
                         const SkPoint texCoords[4], sk_sp<SkBlender> blender, const SkPaint& paint) {
    SkISize lod = SkPatchUtils::GetLevelOfDetail(cubics, &this->localToDevice());
    if (auto vertices = SkPatchUtils::MakeVertices(
                cubics, colors, texCoords, lod.width(), lod.height(), this->imageInfo().colorSpace())) {
        this->drawVertices(vertices.get(), std::move(blender), paint);
    }
}

void SkDevice::drawImageLattice(const SkImage* image, const SkCanvas::Lattice& lattice,
                                const SkRect& dst, SkFilterMode filter, const SkPaint& paint) {
    SkLatticeIter iter(lattice, dst);
    SkRect srcR, dstR;
    SkColor c;
    bool isFixedColor = false;
    const SkImageInfo info = SkImageInfo::Make(1, 1, kBGRA_8888_SkColorType, kUnpremul_SkAlphaType);
    while (iter.next(&srcR, &dstR, &isFixedColor, &c)) {
        if (isFixedColor || (srcR.width() <= 1.0f && srcR.height() <= 1.0f &&
                             image->readPixels(nullptr, info, &c, 4, srcR.fLeft, srcR.fTop))) {
            if (0 != c || !paint.isSrcOver()) {
                SkPaint paintCopy(paint);
                paintCopy.setColor(skia_rs_canvas_device_lattice_modulate_color(c, paint.getAlpha()));
                this->drawRect(dstR, paintCopy);
            }
        } else {
            this->drawImageRect(image, &srcR, dstR, SkSamplingOptions(filter), paint,
                                SkCanvas::kStrict_SrcRectConstraint);
        }
    }
}

static SkPoint* quad_to_tris(SkPoint tris[6], SkSpan<const SkPoint> quad) {
    SkASSERT(quad.size() == 4);
    skia_rs_canvas_device_quad_to_tris(rs(quad.data()), rs(tris));
    return tris + 6;
}

void SkDevice::drawAtlas(SkSpan<const SkRSXform> xform, SkSpan<const SkRect> tex,
                         SkSpan<const SkColor> colors, sk_sp<SkBlender> blender, const SkPaint& paint) {
    const size_t quadCount = xform.size();
    uint32_t flags = SkVertices::kHasTexCoords_BuilderFlag |
                     (colors.empty() ? 0 : SkVertices::kHasColors_BuilderFlag);
    SkVertices::Builder builder(SkVertices::kTriangles_VertexMode, quadCount * 6, 0, flags);
    SkPoint *vPos = builder.positions(), *vTex = builder.texCoords();
    SkColor* vCol = builder.colors();
    for (size_t i = 0; i < quadCount; ++i) {
        SkPoint tmp[4];
        xform[i].toQuad(tex[i].width(), tex[i].height(), tmp);
        vPos = quad_to_tris(vPos, tmp);
        vTex = quad_to_tris(vTex, tex[i].toQuad());
        if (!colors.empty()) { SkOpts::memset32(vCol, colors[i], 6); vCol += 6; }
    }
    this->drawVertices(builder.detach().get(), std::move(blender), paint);
}

void SkDevice::drawEdgeAAQuad(const SkRect& r, const SkPoint clip[4], SkCanvas::QuadAAFlags aa,
                              const SkColor4f& color, SkBlendMode mode) {
    SkPaint paint;
    paint.setColor4f(color);
    paint.setBlendMode(mode);
    paint.setAntiAlias(aa == SkCanvas::kAll_QuadAAFlags);
    if (clip) { this->drawPath(SkPath::Polygon({clip, 4}, true), paint); }
    else      { this->drawRect(r, paint); }
}

void SkDevice::drawEdgeAAImageSet(const SkCanvas::ImageSetEntry images[], int count,
                                  const SkPoint dstClips[], const SkMatrix preViewMatrices[],
                                  const SkSamplingOptions& sampling, const SkPaint& paint,
                                  SkCanvas::SrcRectConstraint constraint) {
    SkASSERT(paint.getStyle() == SkPaint::kFill_Style && !paint.getPathEffect());
    SkPaint entryPaint = paint;
    const SkM44 baseLocalToDevice = this->localToDevice44();
    int clipIndex = 0;
    for (int i = 0; i < count; ++i) {
        entryPaint.setAntiAlias(images[i].fAAFlags == SkCanvas::kAll_QuadAAFlags);
        entryPaint.setAlphaf(paint.getAlphaf() * images[i].fAlpha);
        SkASSERT(images[i].fMatrixIndex < 0 || preViewMatrices);
        if (images[i].fMatrixIndex >= 0) {
            this->setLocalToDevice(baseLocalToDevice * SkM44(preViewMatrices[images[i].fMatrixIndex]));
        }
        SkASSERT(!images[i].fHasClip || dstClips);
        if (images[i].fHasClip) {
            this->pushClipStack();
            this->clipPath(SkPath::Polygon({dstClips + clipIndex, 4}, true),
                           SkClipOp::kIntersect, entryPaint.isAntiAlias());
            clipIndex += 4;
        }
        this->drawImageRect(images[i].fImage.get(), &images[i].fSrcRect, images[i].fDstRect,
                            sampling, entryPaint, constraint);
        if (images[i].fHasClip)          { this->popClipStack(); }
        if (images[i].fMatrixIndex >= 0) { this->setLocalToDevice(baseLocalToDevice); }
    }
}

void SkDevice::drawDrawable(SkCanvas* canvas, SkDrawable* drawable, const SkMatrix* matrix) {
    drawable->draw(canvas, matrix);
}
void SkDevice::drawSpecial(SkSpecialImage*, const SkMatrix&, const SkSamplingOptions&,
                           const SkPaint&, SkCanvas::SrcRectConstraint) {}
void SkDevice::drawCoverageMask(const SkSpecialImage*, const SkMatrix&,
                                const SkSamplingOptions&, const SkPaint&) {
    SK_ABORT("Must override if useDrawCoverageMaskForMaskFilters() is true");
}
sk_sp<SkSpecialImage> SkDevice::snapSpecial(const SkIRect&, bool) { return nullptr; }
sk_sp<SkSpecialImage> SkDevice::snapSpecialScaled(const SkIRect&, const SkISize&) { return nullptr; }
sk_sp<SkSpecialImage> SkDevice::snapSpecial() {
    return this->snapSpecial(SkIRect::MakeWH(this->width(), this->height()));
}
sk_sp<skif::Backend> SkDevice::createImageFilteringBackend(const SkSurfaceProps& surfaceProps,
                                                           SkColorType colorType) const {
    return skif::MakeRasterBackend(surfaceProps, colorType);
}

void SkDevice::drawDevice(SkDevice* device, const SkSamplingOptions& sampling, const SkPaint& paint) {
    if (sk_sp<SkSpecialImage> deviceImage = device->snapSpecial()) {
        SkMatrix relativeTransform = device->getRelativeTransform(*this).asM33();
        const bool strict = skia_rs_canvas_device_draw_device_is_strict(
                sampling == SkFilterMode::kNearest, rs(&relativeTransform));
        this->drawSpecial(deviceImage.get(), relativeTransform, sampling, paint,
                          strict ? SkCanvas::kStrict_SrcRectConstraint
                                 : SkCanvas::kFast_SrcRectConstraint);
    }
}

void SkDevice::drawFilteredImage(const skif::Mapping& mapping, SkSpecialImage* src,
                                 SkColorType colorType, const SkImageFilter* filter,
                                 const SkSamplingOptions& sampling, const SkPaint& paint) {
    SkASSERT(!paint.getImageFilter() && !paint.getMaskFilter());
    auto targetOutput = mapping.deviceToLayer(skif::DeviceSpace<SkIRect>(this->devClipBounds()));
    if (colorType == kUnknown_SkColorType) { colorType = kRGBA_8888_SkColorType; }
    skif::Stats stats;
    skif::Context ctx{this->createImageFilteringBackend(src ? src->props() : this->surfaceProps(), colorType),
                      mapping, targetOutput, skif::FilterResult(sk_ref_sp(src)),
                      this->imageInfo().colorSpace(), &stats};
    SkIPoint offset;
    sk_sp<SkSpecialImage> result = as_IFB(filter)->filterImage(ctx).imageAndOffset(ctx, &offset);
    stats.reportStats();
    if (result) {
        SkMatrix m = mapping.layerToDevice().asM33();
        m.preTranslate(offset.fX, offset.fY);
        this->drawSpecial(result.get(), m, sampling, paint);
    }
}

bool SkDevice::accessPixels(SkPixmap* pmap) { SkPixmap tmp; return this->onAccessPixels(pmap ? pmap : &tmp); }
bool SkDevice::peekPixels(SkPixmap* pmap) { SkPixmap tmp; return this->onPeekPixels(pmap ? pmap : &tmp); }

static sk_sp<SkShader> make_post_inverse_lm(const SkShader* shader, const SkMatrix& lm) {
    auto inverse_lm = lm.invert();
    if (!shader || !inverse_lm) { return nullptr; }
#if defined(SK_BUILD_FOR_ANDROID_FRAMEWORK)
    SkMatrix prev_lm;
    if (auto nested = as_SB(shader)->makeAsALocalMatrixShader(&prev_lm)) { shader = nested.get(); }
    return shader->makeWithLocalMatrix(*inverse_lm * prev_lm);
#endif
    return shader->makeWithLocalMatrix(*inverse_lm);
}

void SkDevice::drawGlyphRunList(SkCanvas* canvas, const sktext::GlyphRunList& glyphRunList,
                                const SkPaint& paint) {
    if (!this->localToDevice().isFinite()) { return; }
    if (!glyphRunList.hasRSXForm()) { this->onDrawGlyphRunList(canvas, glyphRunList, paint); }
    else                            { this->simplifyGlyphRunRSXFormAndRedraw(canvas, glyphRunList, paint); }
}

void SkDevice::simplifyGlyphRunRSXFormAndRedraw(SkCanvas* canvas,
                                                const sktext::GlyphRunList& glyphRunList,
                                                const SkPaint& paint) {
    for (const sktext::GlyphRun& run : glyphRunList) {
        if (run.scaledRotations().empty()) {
            this->drawGlyphRunList(canvas, glyphRunList.builder()->makeGlyphRunList(run, paint, {0, 0}), paint);
            continue;
        }
        SkPoint origin = glyphRunList.origin(), sharedPos{0, 0};
        SkGlyphID sharedGlyphID;
        sktext::GlyphRun glyphRun{run.font(), {&sharedPos, 1}, {&sharedGlyphID, 1}, {}, {}, {}};
        for (auto [i, glyphID, pos] : SkMakeEnumerate(run.source())) {
            sharedGlyphID = glyphID;
            auto [scos, ssin] = run.scaledRotations()[i];
            SkMatrix glyphToLocal;
            glyphToLocal.setRSXform(SkRSXform::Make(scos, ssin, pos.x(), pos.y()))
                        .postTranslate(origin.x(), origin.y());
            SkPaint invertingPaint{paint};
            invertingPaint.setShader(make_post_inverse_lm(paint.getShader(), glyphToLocal));
            SkAutoCanvasRestore acr(canvas, true);
            canvas->concat(SkM44(glyphToLocal));
            this->drawGlyphRunList(
                    canvas, glyphRunList.builder()->makeGlyphRunList(glyphRun, paint, {0, 0}), invertingPaint);
        }
    }
}

sk_sp<sktext::gpu::Slug> SkDevice::convertGlyphRunListToSlug(const sktext::GlyphRunList&, const SkPaint&) { return nullptr; }
void SkDevice::drawSlug(SkCanvas*, const sktext::gpu::Slug*, const SkPaint&) { SK_ABORT("Slug drawing not supported."); }
sk_sp<SkSurface> SkDevice::makeSurface(SkImageInfo const&, SkSurfaceProps const&) { return nullptr; }

SkScalerContextFlags SkDevice::scalerContextFlags() const {
    const SkColorSpace* const cs = fInfo.colorSpace();
    return static_cast<SkScalerContextFlags>(
            skia_rs_canvas_device_scaler_context_flags(cs != nullptr, cs && cs->gammaIsLinear()));
}

SkNoPixelsDevice::SkNoPixelsDevice(const SkIRect& bounds, const SkSurfaceProps& props)
        : SkNoPixelsDevice(bounds, props, nullptr) {}

SkNoPixelsDevice::SkNoPixelsDevice(const SkIRect& bounds, const SkSurfaceProps& props,
                                   sk_sp<SkColorSpace> colorSpace)
        : SkDevice(SkImageInfo::Make(bounds.size(), kUnknown_SkColorType, kUnknown_SkAlphaType,
                                     std::move(colorSpace)), props) {
    this->setOrigin(SkM44(), bounds.left(), bounds.top());
    fClipStack.emplace_back(this->bounds(), /*isAA=*/false, /*isRect=*/true);
}

bool SkNoPixelsDevice::resetForNextPicture(const SkIRect& bounds) {
    SkASSERT(this->isPixelAlignedToGlobal());
    if (bounds.width() != this->width() || bounds.height() != this->height()) { return false; }
    SkASSERT(fClipStack.size() == 1 && fClipStack[0].fDeferredSaveCount == 0);
    fClipStack[0].fClipBounds = this->bounds();
    fClipStack[0].fIsAA = false;
    fClipStack[0].fIsRect = true;
    this->setOrigin(SkM44(), bounds.left(), bounds.top());
    return true;
}

void SkNoPixelsDevice::pushClipStack() { SkASSERT(!fClipStack.empty()); fClipStack.back().fDeferredSaveCount++; }
void SkNoPixelsDevice::popClipStack() {
    SkASSERT(!fClipStack.empty());
    if (fClipStack.back().fDeferredSaveCount > 0) { fClipStack.back().fDeferredSaveCount--; }
    else { fClipStack.pop_back(); SkASSERT(!fClipStack.empty()); }
}

SkNoPixelsDevice::ClipState& SkNoPixelsDevice::writableClip() {
    SkASSERT(!fClipStack.empty());
    ClipState& cur = fClipStack.back();
    if (cur.fDeferredSaveCount > 0) {
        cur.fDeferredSaveCount--;
        return fClipStack.emplace_back(cur.fClipBounds, cur.fIsAA, cur.fIsRect);
    }
    return cur;
}

void SkNoPixelsDevice::clipRect(const SkRect& r, SkClipOp op, bool aa) {
    this->writableClip().op(op, this->localToDevice44(), r, aa, true);
}
void SkNoPixelsDevice::clipRRect(const SkRRect& rr, SkClipOp op, bool aa) {
    this->writableClip().op(op, this->localToDevice44(), rr.getBounds(), aa, rr.isRect());
}
void SkNoPixelsDevice::clipPath(const SkPath& path, SkClipOp op, bool aa) {
    if (path.isInverseFillType()) {
        op = (op == SkClipOp::kDifference ? SkClipOp::kIntersect : SkClipOp::kDifference);
    }
    this->writableClip().op(op, this->localToDevice44(), path.getBounds(), aa, false);
}
void SkNoPixelsDevice::clipRegion(const SkRegion& globalRgn, SkClipOp op) {
    this->writableClip().op(op, this->globalToDevice(), SkRect::Make(globalRgn.getBounds()),
                            false, globalRgn.isRect());
}
void SkNoPixelsDevice::onClipShader(sk_sp<SkShader>) { this->writableClip().fIsRect = false; }

void SkNoPixelsDevice::replaceClip(const SkIRect& rect) {
    auto& clip = this->writableClip();
    clip.fClipBounds = from_rs(skia_rs_canvas_no_pixels_replace_clip(
            rs(&this->globalToDevice()), to_rs(rect), to_rs(this->bounds())));
    clip.fIsRect = true;
    clip.fIsAA = false;
}

void SkNoPixelsDevice::ClipState::op(SkClipOp op, const SkM44& transform, const SkRect& bounds,
                                     bool isAA, bool fillsBounds) {
    NoPixelsClipState out = skia_rs_canvas_no_pixels_clip_op(
            NoPixelsClipState{to_rs(fClipBounds), fIsAA, fIsRect},
            static_cast<int32_t>(op), rs(&transform), to_rs(bounds), isAA, fillsBounds);
    fClipBounds = from_rs(out.clip_bounds);
    fIsAA = out.is_aa;
    fIsRect = out.is_rect;
}

// ============================================================================
// SkBitmapDevice.cpp
// ============================================================================

struct Bounder {
    SkRect fBounds;
    bool fHasBounds;
    Bounder(const SkRect& r, const SkPaint& paint) {
        if ((fHasBounds = paint.canComputeFastBounds())) { fBounds = paint.computeFastBounds(r, &fBounds); }
    }
    bool hasBounds() const { return fHasBounds; }
    const SkRect* bounds() const { return fHasBounds ? &fBounds : nullptr; }
    operator const SkRect*() const { return this->bounds(); }
};

class SkDrawTiler {
    SK_ONLY_STACK_ALLOCATABLE;
    SkBitmapDevice* fDevice;
    SkPixmap fRootPixmap;
    SkIRect fSrcBounds;
    skcpu::Draw fDraw;
    std::optional<SkMatrix> fTileMatrix;
    SkRasterClip fTileRC;
    SkIPoint fOrigin;
    bool fDone, fNeedsTiling;

public:
    static bool NeedsTiling(SkBitmapDevice* dev) {
        return skia_rs_canvas_draw_tiler_needs_tiling(dev->width(), dev->height());
    }

    SkDrawTiler(SkBitmapDevice* dev, const SkRect* bounds) : fDevice(dev) {
        if (!fDevice->accessPixels(&fRootPixmap)) { fRootPixmap.reset(fDevice->imageInfo(), nullptr, 0); }
        DrawTilerInit init = skia_rs_canvas_draw_tiler_init(
                to_rs(fDevice->fRCStack.rc().getBounds()), rs(&fDevice->localToDevice()), rs(bounds));
        fNeedsTiling = init.needs_tiling;
        fDone = init.done;
        fSrcBounds = from_rs(init.src_bounds);
        fOrigin = from_rs(init.origin);
        if (fNeedsTiling) {
            fDraw.fRC = &fTileRC;
        } else {
            fDraw.fDst = fRootPixmap;
            fDraw.fCTM = &fDevice->localToDevice();
            fDraw.fRC = &fDevice->fRCStack.rc();
        }
        fDraw.fProps = &fDevice->surfaceProps();
    }

    bool needsTiling() const { return fNeedsTiling; }

    const skcpu::Draw* next() {
        if (fDone) { return nullptr; }
        if (fNeedsTiling) {
            do { this->stepAndSetupTileDraw(); } while (!fDone && fTileRC.isEmpty());
            if (fTileRC.isEmpty()) { SkASSERT(fDone); return nullptr; }
        } else {
            fDone = true;
        }
        return &fDraw;
    }

private:
    void stepAndSetupTileDraw() {
        SkASSERT(!fDone && fNeedsTiling);
        DrawTilerStep step = skia_rs_canvas_draw_tiler_step(
                to_rs(fOrigin), to_rs(fSrcBounds), rs(&fDevice->localToDevice()));
        fOrigin = from_rs(step.origin);
        fDone = step.done;
        SkIRect tileBounds = from_rs(step.tile_bounds);
        SkASSERT(!tileBounds.isEmpty());
        SkASSERT_RELEASE(fRootPixmap.extractSubset(&fDraw.fDst, tileBounds));
        fTileMatrix = from_rs(step.tile_matrix);
        fDraw.fCTM = &fTileMatrix.value();
        fDevice->fRCStack.rc().translate(-fOrigin.x(), -fOrigin.y(), &fTileRC);
        fTileRC.op(SkIRect::MakeSize(fDraw.fDst.dimensions()), SkClipOp::kIntersect);
    }
};

#define LOOP_TILER(code, boundsPtr) \
    SkDrawTiler priv_tiler(this, boundsPtr); \
    while (const skcpu::Draw* priv_draw = priv_tiler.next()) { priv_draw->code; }

class SkBitmapDevice::BDDraw : public skcpu::Draw {
public:
    BDDraw(SkBitmapDevice* dev) {
        if (!dev->accessPixels(&fDst)) { fDst.reset(dev->imageInfo(), nullptr, 0); }
        fCTM = &dev->localToDevice();
        fRC = &dev->fRCStack.rc();
    }
};

static bool valid_for_bitmap_device(const SkImageInfo& info, SkAlphaType* newAlphaType) {
    BitmapDeviceValidation v = skia_rs_canvas_valid_for_bitmap_device(
            info.width(), info.height(), static_cast<int32_t>(info.colorType()),
            static_cast<int32_t>(info.alphaType()), SkColorTypeIsAlwaysOpaque(info.colorType()));
    if (!v.valid) { return false; }
    if (newAlphaType) { *newAlphaType = static_cast<SkAlphaType>(v.new_alpha_type); }
    return true;
}

SkBitmapDevice::SkBitmapDevice(const SkBitmap& bitmap)
        : SkBitmapDevice(skcpu::Recorder::TODO(), bitmap) {}
SkBitmapDevice::SkBitmapDevice(const SkBitmap& bitmap, const SkSurfaceProps& surfaceProps,
                               SkRasterHandleAllocator::Handle hndl)
        : SkBitmapDevice(skcpu::Recorder::TODO(), bitmap, surfaceProps, hndl) {}
SkBitmapDevice::SkBitmapDevice(skcpu::Recorder* recorder, const SkBitmap& bitmap)
        : SkBitmapDevice(recorder, bitmap, SkSurfaceProps(), nullptr) {}
SkBitmapDevice::SkBitmapDevice(skcpu::Recorder* recorder, const SkBitmap& bitmap,
                               const SkSurfaceProps& surfaceProps, SkRasterHandleAllocator::Handle hndl)
        : SkDevice(bitmap.info(), surfaceProps), fRasterHandle(hndl), fRecorder(recorder)
        , fBitmap(bitmap), fRCStack(bitmap.width(), bitmap.height())
        , fGlyphPainter(this->surfaceProps(), bitmap.colorType(), bitmap.colorSpace()) {
    SkASSERT(valid_for_bitmap_device(bitmap.info(), nullptr));
}

SkRecorder* SkBitmapDevice::baseRecorder() const { return fRecorder; }

sk_sp<SkBitmapDevice> SkBitmapDevice::Create(const SkImageInfo& origInfo,
                                             const SkSurfaceProps& surfaceProps,
                                             SkRasterHandleAllocator* allocator) {
    SkAlphaType newAT = origInfo.alphaType();
    if (!valid_for_bitmap_device(origInfo, &newAT)) { return nullptr; }
    SkRasterHandleAllocator::Handle hndl = nullptr;
    const SkImageInfo info = origInfo.makeAlphaType(newAT);
    SkBitmap bitmap;
    if (kUnknown_SkColorType == info.colorType()) {
        if (!bitmap.setInfo(info)) { return nullptr; }
    } else if (allocator) {
        if (!(hndl = allocator->allocBitmap(info, &bitmap))) { return nullptr; }
    } else if (info.isOpaque()) {
        if (!bitmap.tryAllocPixels(info)) { return nullptr; }
    } else if (!bitmap.tryAllocPixelsFlags(info, SkBitmap::kZeroPixels_AllocFlag)) {
        return nullptr;
    }
    return sk_make_sp<SkBitmapDevice>(bitmap, surfaceProps, hndl);
}

void SkBitmapDevice::replaceBitmapBackendForRasterSurface(const SkBitmap& bm) {
    SkASSERT(bm.width() == fBitmap.width() && bm.height() == fBitmap.height());
    fBitmap = bm;
}

sk_sp<SkDevice> SkBitmapDevice::createDevice(const CreateInfo& cinfo, const SkPaint* layerPaint) {
    SkImageInfo info = cinfo.fInfo;
    if (layerPaint && layerPaint->getImageFilter()) { info = info.makeColorType(kN32_SkColorType); }
    return SkBitmapDevice::Create(
            info, this->surfaceProps().cloneWithPixelGeometry(cinfo.fPixelGeometry), cinfo.fAllocator);
}

bool SkBitmapDevice::onAccessPixels(SkPixmap* pmap) {
    if (!this->onPeekPixels(pmap)) { return false; }
    fBitmap.notifyPixelsChanged();
    return true;
}

bool SkBitmapDevice::onPeekPixels(SkPixmap* pmap) {
    if (fBitmap.getPixels() && kUnknown_SkColorType != fBitmap.colorType()) {
        pmap->reset(fBitmap.info(), fBitmap.getPixels(), fBitmap.rowBytes());
        return true;
    }
    return false;
}

bool SkBitmapDevice::onWritePixels(const SkPixmap& pm, int x, int y) {
    if (fBitmap.getPixels() && fBitmap.writePixels(pm, x, y)) {
        fBitmap.notifyPixelsChanged();
        return true;
    }
    return false;
}

bool SkBitmapDevice::onReadPixels(const SkPixmap& pm, int x, int y) { return fBitmap.readPixels(pm, x, y); }
void SkBitmapDevice::drawPaint(const SkPaint& paint) { BDDraw(this).drawPaint(paint); }
void SkBitmapDevice::drawPoints(SkCanvas::PointMode mode, SkSpan<const SkPoint> pts, const SkPaint& paint) {
    LOOP_TILER(drawPoints(mode, pts, paint, nullptr), nullptr)
}
void SkBitmapDevice::drawRect(const SkRect& r, const SkPaint& paint) { LOOP_TILER(drawRect(r, paint), Bounder(r, paint)) }
void SkBitmapDevice::drawOval(const SkRect& oval, const SkPaint& paint) { LOOP_TILER(drawOval(oval, paint), Bounder(oval, paint)) }
void SkBitmapDevice::drawRRect(const SkRRect& rr, const SkPaint& paint) {
    LOOP_TILER(drawRRect(rr, paint), Bounder(rr.getBounds(), paint))
}

void SkBitmapDevice::drawPath(const SkPath& path, const SkPaint& paint) {
    const SkRect* bounds = (SkDrawTiler::NeedsTiling(this) && !path.isInverseFillType())
                                   ? &path.getBounds() : nullptr;
    SkDrawTiler tiler(this, bounds ? Bounder(*bounds, paint).bounds() : nullptr);
    while (const skcpu::Draw* draw = tiler.next()) { draw->drawPath(path, paint, nullptr); }
}

void SkBitmapDevice::drawBitmap(const SkBitmap& bitmap, const SkMatrix& matrix,
                                const SkRect* dstOrNull, const SkSamplingOptions& sampling,
                                const SkPaint& paint, sk_sp<SkMipmap> mips) {
    const SkRect* bounds = dstOrNull;
    SkRect storage;
    if (!bounds && SkDrawTiler::NeedsTiling(this)) {
        matrix.mapRect(&storage, SkRect::MakeIWH(bitmap.width(), bitmap.height()));
        if (Bounder b(storage, paint); b.hasBounds()) { storage = *b.bounds(); bounds = &storage; }
    }
    LOOP_TILER(drawBitmap(bitmap, matrix, dstOrNull, sampling, paint, mips), bounds)
}

void SkBitmapDevice::drawImageRect(const SkImage* image, const SkRect* src, const SkRect& dst,
                                   const SkSamplingOptions& sampling, const SkPaint& paint,
                                   SkCanvas::SrcRectConstraint constraint) {
    SkASSERT(image && dst.isFinite() && dst.isSorted());
    SkBitmap bitmap;
    auto imageBase = as_IB(image);
    if (!imageBase->getROPixels(imageBase->directContext(), &bitmap)) { return; }
    sk_sp<SkMipmap> mips = imageBase->refMips();

    BitmapImageRectPlan plan = skia_rs_canvas_bitmap_image_rect_plan(
            bitmap.width(), bitmap.height(), rs(src), to_rs(dst),
            SkCanvas::kFast_SrcRectConstraint == constraint, sampling == SkSamplingOptions());
    if (plan.action == 0) { return; }

    SkRect planDstRect = from_rs(plan.dst_rect), planTmpSrc = from_rs(plan.tmp_src);
    SkIRect planSrcIR = from_rs(plan.src_ir);
    const SkRect* dstPtr = plan.use_tmp_dst ? &planDstRect : &dst;
    const SkBitmap* bitmapPtr = &bitmap;
    SkBitmap tmpBitmap;
    SkMatrix matrix = from_rs(plan.matrix);

    if (plan.action != 1) {
        bool tryDrawBitmap = true;
        if (plan.action == 2) {
            if (!bitmap.extractSubset(&tmpBitmap, planSrcIR)) { return; }
            bitmapPtr = &tmpBitmap;
            mips = nullptr;
#ifdef SK_DRAWBITMAPRECT_FAST_OFFSET
            SkRect extractedBounds = SkRect::MakeXYWH(
                    planSrcIR.fLeft > 0 ? SkIntToScalar(planSrcIR.fLeft) : 0,
                    planSrcIR.fTop > 0 ? SkIntToScalar(planSrcIR.fTop) : 0,
                    SkIntToScalar(bitmapPtr->width()), SkIntToScalar(bitmapPtr->height()));
#else
            SkRect extractedBounds = SkRect::MakeIWH(bitmapPtr->width(), bitmapPtr->height());
#endif
            tryDrawBitmap = (extractedBounds == planTmpSrc);
        }
        if (tryDrawBitmap &&
            skia_rs_canvas_can_apply_dst_matrix_as_ctm(rs(&matrix), paint.getMaskFilter() != nullptr)) {
            this->drawBitmap(*bitmapPtr, matrix, dstPtr, sampling, paint, mips);
            return;
        }
    }

    auto img = SkImage_Raster::MakeFromBitmap(*bitmapPtr, SkCopyPixelsMode::kNever, mips);
    auto shader = img->makeShaderForPaint(paint, SkTileMode::kClamp, SkTileMode::kClamp, sampling, &matrix);
    if (!shader) { return; }
    SkPaint paintWithShader(paint);
    paintWithShader.setStyle(SkPaint::kFill_Style);
    paintWithShader.setShader(std::move(shader));
    this->drawRect(*dstPtr, paintWithShader);
}

void SkBitmapDevice::onDrawGlyphRunList(SkCanvas* canvas, const sktext::GlyphRunList& list,
                                        const SkPaint& paint) {
    SkASSERT(!list.hasRSXForm());
    LOOP_TILER(drawGlyphRunList(canvas, &fGlyphPainter, list, paint), nullptr)
}

void SkBitmapDevice::drawVertices(const SkVertices* vertices, sk_sp<SkBlender> blender,
                                  const SkPaint& paint, bool skipColorXform) {
#ifdef SK_LEGACY_IGNORE_DRAW_VERTICES_BLEND_WITH_NO_SHADER
    if (!paint.getShader()) { blender = SkBlender::Mode(SkBlendMode::kDst); }
#endif
    BDDraw(this).drawVertices(vertices, std::move(blender), paint, skipColorXform);
}

void SkBitmapDevice::drawMesh(const SkMesh&, sk_sp<SkBlender>, const SkPaint&) {}
void SkBitmapDevice::drawAtlas(SkSpan<const SkRSXform> xform, SkSpan<const SkRect> tex,
                               SkSpan<const SkColor> colors, sk_sp<SkBlender> blender,
                               const SkPaint& paint) {
    BDDraw(this).drawAtlas(xform, tex, colors, std::move(blender), paint);
}

void SkBitmapDevice::drawSpecial(SkSpecialImage* src, const SkMatrix& localToDevice,
                                 const SkSamplingOptions& sampling, const SkPaint& paint,
                                 SkCanvas::SrcRectConstraint) {
    SkASSERT(!paint.getImageFilter() && !paint.getMaskFilter() &&
             !src->isGaneshBacked() && !src->isGraphiteBacked());
    SkBitmap resultBM;
    skcpu::Draw draw;
    if (SkSpecialImages::AsBitmap(src, &resultBM) && this->accessPixels(&draw.fDst)) {
        draw.fCTM = &localToDevice;
        draw.fRC = &fRCStack.rc();
        draw.drawBitmap(resultBM, SkMatrix::I(), nullptr, sampling, paint, nullptr);
    }
}

void SkBitmapDevice::drawCoverageMask(const SkSpecialImage* mask, const SkMatrix& maskToDevice,
                                      const SkSamplingOptions& sampling, const SkPaint& paint) {
    SkASSERT(!mask->isGaneshBacked() && !mask->isGraphiteBacked());
    SkBitmap maskBM;
    skcpu::Draw draw;
    if (!SkSpecialImages::AsBitmap(mask, &maskBM) || !this->accessPixels(&draw.fDst)) { return; }
    draw.fRC = &fRCStack.rc();
    draw.fCTM = &maskToDevice;
    draw.drawBitmapAsMask(maskBM, sampling, paint, &this->localToDevice());
}

bool SkBitmapDevice::drawBlurredRRect(const SkRRect& rrect, const SkPaint& paint, SkV2, float) {
    if (!this->localToDevice().isSimilarity()) { return false; }
    SkASSERT(paint.getMaskFilter() && as_MFB(paint.getMaskFilter())->type() == SkMaskFilterBase::Type::kBlur);
    SkDrawTiler tiler(this, Bounder(rrect.getBounds(), paint));
    if (!tiler.needsTiling()) {
        if (const skcpu::Draw* draw = tiler.next()) { return draw->drawRRectNinePatch(rrect, paint); }
    }
    return false;
}

sk_sp<SkSpecialImage> SkBitmapDevice::snapSpecial(const SkIRect& bounds, bool forceCopy) {
    return forceCopy ? SkSpecialImages::CopyFromRaster(bounds, fBitmap, this->surfaceProps())
                     : SkSpecialImages::MakeFromRaster(bounds, fBitmap, this->surfaceProps());
}
sk_sp<SkSurface> SkBitmapDevice::makeSurface(const SkImageInfo& info, const SkSurfaceProps& props) {
    return SkSurfaces::Raster(info, &props);
}
void SkBitmapDevice::pushClipStack() { fRCStack.save(); }
void SkBitmapDevice::popClipStack() { fRCStack.restore(); }
void SkBitmapDevice::clipRect(const SkRect& r, SkClipOp op, bool aa) { fRCStack.clipRect(this->localToDevice(), r, op, aa); }
void SkBitmapDevice::clipRRect(const SkRRect& rr, SkClipOp op, bool aa) { fRCStack.clipRRect(this->localToDevice(), rr, op, aa); }
void SkBitmapDevice::clipPath(const SkPath& p, SkClipOp op, bool aa) { fRCStack.clipPath(this->localToDevice(), p, op, aa); }
void SkBitmapDevice::onClipShader(sk_sp<SkShader> sh) { fRCStack.clipShader(std::move(sh)); }

void SkBitmapDevice::clipRegion(const SkRegion& rgn, SkClipOp op) {
    SkIPoint origin = this->getOrigin();
    SkRegion tmp;
    const SkRegion* ptr = &rgn;
    if (origin.fX | origin.fY) { rgn.translate(-origin.fX, -origin.fY, &tmp); ptr = &tmp; }
    fRCStack.clipRegion(*ptr, op);
}
void SkBitmapDevice::replaceClip(const SkIRect& rect) {
    fRCStack.replaceClip(SkMatrixPriv::MapRect(this->globalToDevice(), SkRect::Make(rect)).round());
}

bool SkBitmapDevice::isClipWideOpen() const {
    const SkRasterClip& rc = fRCStack.rc();
    const bool isBW = rc.isBW();
    return skia_rs_canvas_bitmap_is_clip_wide_open(
            isBW, isBW && rc.bwRgn().isRect(),
            to_rs(isBW ? rc.bwRgn().getBounds() : SkIRect::MakeEmpty()), this->width(), this->height());
}
bool SkBitmapDevice::isClipEmpty() const { return fRCStack.rc().isEmpty(); }
bool SkBitmapDevice::isClipRect() const {
    const SkRasterClip& rc = fRCStack.rc();
    return skia_rs_canvas_bitmap_is_clip_rect(rc.isEmpty(), rc.isRect(), SkToBool(rc.clipShader()));
}
bool SkBitmapDevice::isClipAntiAliased() const { return !fRCStack.rc().isEmpty() && fRCStack.rc().isAA(); }
void SkBitmapDevice::android_utils_clipAsRgn(SkRegion* rgn) const {
    const SkRasterClip& rc = fRCStack.rc();
    if (rc.isAA()) { rgn->setRect(rc.getBounds()); } else { *rgn = rc.bwRgn(); }
}
SkIRect SkBitmapDevice::devClipBounds() const { return fRCStack.rc().getBounds(); }
#undef LOOP_TILER

// ============================================================================
// SkClipStackDevice.cpp
// ============================================================================

SkIRect SkClipStackDevice::devClipBounds() const {
    SkIRect r = fClipStack.bounds(this->imageInfo().bounds()).roundOut();
    SkASSERT(r.isEmpty() || this->imageInfo().bounds().contains(r));
    return r;
}
void SkClipStackDevice::pushClipStack() { fClipStack.save(); }
void SkClipStackDevice::popClipStack() { fClipStack.restore(); }
void SkClipStackDevice::clipRect(const SkRect& r, SkClipOp op, bool aa) { fClipStack.clipRect(r, this->localToDevice(), op, aa); }
void SkClipStackDevice::clipRRect(const SkRRect& rr, SkClipOp op, bool aa) { fClipStack.clipRRect(rr, this->localToDevice(), op, aa); }
void SkClipStackDevice::clipPath(const SkPath& p, SkClipOp op, bool aa) { fClipStack.clipPath(p, this->localToDevice(), op, aa); }
void SkClipStackDevice::onClipShader(sk_sp<SkShader> sh) { fClipStack.clipShader(std::move(sh)); }

void SkClipStackDevice::clipRegion(const SkRegion& rgn, SkClipOp op) {
    SkPathBuilder builder;
    rgn.addBoundaryPath(&builder);
    builder.transform(SkMatrix::Translate(-this->getOrigin()));
    fClipStack.clipPath(builder.detach(), SkMatrix::I(), op, false);
}
void SkClipStackDevice::replaceClip(const SkIRect& rect) {
    fClipStack.replaceClip(SkMatrixPriv::MapRect(this->globalToDevice(), SkRect::Make(rect)), false);
}
bool SkClipStackDevice::isClipAntiAliased() const {
    SkClipStack::B2TIter iter(fClipStack);
    while (const auto* e = iter.next()) { if (e->isAA()) { return true; } }
    return false;
}
bool SkClipStackDevice::isClipWideOpen() const {
    return fClipStack.quickContains(SkRect::MakeIWH(this->width(), this->height()));
}
bool SkClipStackDevice::isClipEmpty() const {
    return fClipStack.isEmpty(SkIRect::MakeWH(this->width(), this->height()));
}
bool SkClipStackDevice::isClipRect() const {
    if (this->isClipWideOpen()) { return true; }
    if (this->isClipEmpty())    { return false; }
    SkClipStack::BoundsType bt;
    bool isIsect;
    SkRect bounds;
    fClipStack.getBounds(&bounds, &bt, &isIsect);
    return isIsect && bt == SkClipStack::kNormal_BoundsType;
}

void SkClipStackDevice::android_utils_clipAsRgn(SkRegion* rgn) const {
    SkClipStack::BoundsType bt;
    bool isIsect;
    SkRect bounds;
    fClipStack.getBounds(&bounds, &bt, &isIsect);
    if (isIsect && SkClipStack::kNormal_BoundsType == bt) {
        rgn->setRect(bounds.round());
        return;
    }
    SkRegion boundsRgn({0, 0, this->width(), this->height()});
    *rgn = boundsRgn;
    SkClipStack::B2TIter iter(fClipStack);
    while (auto elem = iter.next()) {
        if (elem->isReplaceOp()) {
            rgn->setRect(elem->getDeviceSpaceRect().round());
        } else {
            SkRegion tmpRgn;
            tmpRgn.setPath(elem->asDeviceSpacePath(), boundsRgn);
            rgn->op(tmpRgn, static_cast<SkRegion::Op>(elem->getOp()));
        }
    }
}

// ============================================================================
// src/image/SkTiledImageUtils.cpp
// ============================================================================

namespace SkTiledImageUtils {
void DrawImageRect(SkCanvas* canvas, const SkImage* image, const SkRect& src, const SkRect& dst,
                   const SkSamplingOptions& sampling, const SkPaint* paint,
                   SkCanvas::SrcRectConstraint constraint) {
    if (!image || !canvas) { return; }
    if (!SkCanvasPriv::TopDevice(canvas)->drawAsTiledImageRect(
                canvas, image, &src, dst, sampling, paint ? *paint : SkPaint(), constraint)) {
        canvas->drawImageRect(image, src, dst, sampling, paint, constraint);
    }
}

void GetImageKeyValues(const SkImage* image, uint32_t keyValues[kNumImageKeyValues]) {
    if (!image || !keyValues) {
        if (keyValues) { memset(keyValues, 0, kNumImageKeyValues * sizeof(uint32_t)); }
        return;
    }
    const SkImage_Base* imageBase = as_IB(image);
    if (const SkBitmap* bm = imageBase->onPeekBitmap()) {
        skia_rs_canvas_tiled_image_bitmap_keys(
                bm->pixelRef()->getGenerationID(), to_rs(image->bounds()),
                to_rs(bm->pixelRefOrigin()), keyValues);
        return;
    }
    if (imageBase->type() == SkImage_Base::Type::kLazyPicture &&
        static_cast<const SkImage_Picture*>(imageBase)->getImageKeyValues(keyValues)) {
        return;
    }
    skia_rs_canvas_tiled_image_unique_id_keys(image->uniqueID(), keyValues);
}
}  // namespace SkTiledImageUtils
