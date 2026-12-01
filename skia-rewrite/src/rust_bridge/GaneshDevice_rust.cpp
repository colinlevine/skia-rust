/*
 * Safe Rust bridge for Phase 4A.13 (`skia-rs-ganesh-surface`):
 *   - src/gpu/ganesh/Device.cpp
 *   - src/gpu/ganesh/Device_drawTexture.cpp
 *   - src/gpu/ganesh/GrCanvas.cpp
 */

#include "src/gpu/ganesh/Device.h"
#include "src/gpu/ganesh/GrCanvas.h"

#include "include/android/SkCanvasAndroid.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkMesh.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkRegion.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurface.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkVertices.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/SkSurfaceGanesh.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTPin.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/Slug.h"
#include "include/private/gpu/ganesh/GrImageContext.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkCanvasPriv.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDevice.h"
#include "src/core/SkDraw.h"
#include "src/core/SkImageFilterTypes.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkLatticeIter.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkSpecialImage.h"
#include "src/core/SkStrikeCache.h"
#include "src/core/SkTLazy.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkVerticesPriv.h"
#include "src/gpu/BlurUtils.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/TiledTextureUtils.h"
#include "src/gpu/ganesh/ClipStack.h"
#include "src/gpu/ganesh/GrAuditTrail.h"
#include "src/gpu/ganesh/GrBlurUtils.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColorInfo.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrFPArgs.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrFragmentProcessors.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrOpsTypes.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrTracing.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceContext.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/SurfaceFillContext.h"
#include "src/gpu/ganesh/effects/GrBlendFragmentProcessor.h"
#include "src/gpu/ganesh/effects/GrDisableColorXP.h"
#include "src/gpu/ganesh/effects/GrRRectEffect.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/geometry/GrRect.h"
#include "src/gpu/ganesh/geometry/GrShape.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/image/GrImageUtils.h"
#include "src/gpu/ganesh/image/SkImage_Ganesh.h"
#include "src/gpu/ganesh/image/SkSpecialImage_Ganesh.h"
#include "src/gpu/ganesh/ops/AtlasTextOp.h"
#include "src/image/SkImage_Base.h"
#include "src/shaders/SkShaderBase.h"
#include "src/text/GlyphRun.h"
#include "src/text/gpu/SlugImpl.h"
#include "src/text/gpu/SubRunContainer.h"

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <tuple>
#include <utility>

class GrBackendSemaphore;
class GrClip;
struct SkDrawShadowRec;

using namespace skia_private;

#define ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(fContext->priv().singleOwner())

#if defined(GPU_TEST_UTILS)
int gOverrideMaxTextureSizeGanesh = 0;
std::atomic<int> gNumTilesDrawnGanesh{0};
#endif

namespace {

extern "C" {
bool skia_rs_ganesh_surface_check_device_alpha_type(int32_t alpha_type,
                                                    bool init_clear,
                                                    uint32_t* out_flags);
bool skia_rs_ganesh_surface_force_aa_clip(int32_t num_samples, bool always_antialias);
bool skia_rs_ganesh_surface_is_hairline_points_draw(float stroke_width,
                                                    bool has_scales,
                                                    float scale_min,
                                                    float scale_max,
                                                    bool is_lines_or_polygon,
                                                    bool avoid_line_draws);
bool skia_rs_ganesh_surface_strip_lattice_rgb(bool is_alpha_only, uint32_t paint_color);
bool skia_rs_ganesh_surface_can_ignore_linear_subset(SkRect src_subset,
                                                     const float* m9,
                                                     int32_t num_samples);
bool skia_rs_ganesh_surface_can_use_draw_texture(bool has_cf,
                                                 bool has_shader,
                                                 bool has_mf,
                                                 bool has_if,
                                                 bool has_blender,
                                                 bool is_aniso,
                                                 bool use_cubic,
                                                 bool has_mipmap);
void skia_rs_ganesh_surface_texture_color_non_alpha(float paint_alpha,
                                                    float entry_alpha,
                                                    float* out_rgba4);
bool skia_rs_ganesh_surface_promote_strict_constraint(bool already_strict,
                                                      bool proxy_is_functionally_exact,
                                                      SkRect proxy_bounds,
                                                      SkRect src_rect);
bool skia_rs_ganesh_surface_coverage_mask_matrices(const float* local_to_device9,
                                                   const float* mask_to_device9,
                                                   int32_t subset_left,
                                                   int32_t subset_top,
                                                   float* out_texture_mask_space9,
                                                   float* out_mask_to_local9);
void skia_rs_ganesh_surface_direct_blur_src_outset(float xformed_sigma,
                                                   float scale_x,
                                                   float scale_y,
                                                   float* out_x,
                                                   float* out_y);
}

inline GrPrimitiveType point_mode_to_primitive_type(SkCanvas::PointMode mode) {
    switch (mode) {
        case SkCanvas::kPoints_PointMode:
            return GrPrimitiveType::kPoints;
        case SkCanvas::kLines_PointMode:
            return GrPrimitiveType::kLines;
        case SkCanvas::kPolygon_PointMode:
            return GrPrimitiveType::kLineStrip;
    }
    SK_ABORT("Unexpected mode");
}

std::unique_ptr<GrFragmentProcessor> make_inverse_rrect_fp(const SkMatrix& viewMatrix,
                                                           const SkRRect& rrect,
                                                           GrAA aa,
                                                           const GrShaderCaps& shaderCaps) {
    if (auto rr = rrect.transform(viewMatrix)) {
        auto edgeType = (aa == GrAA::kYes) ? GrClipEdgeType::kInverseFillAA
                                           : GrClipEdgeType::kInverseFillBW;
        auto [success, fp] = GrRRectEffect::Make(nullptr, edgeType, *rr, shaderCaps);
        return success ? std::move(fp) : nullptr;
    }
    return nullptr;
}

bool init_vertices_paint(skgpu::ganesh::SurfaceDrawContext* sdc,
                         const SkPaint& skPaint,
                         const SkMatrix& ctm,
                         SkBlender* blender,
                         bool hasColors,
                         GrPaint* grPaint) {
    if (hasColors) {
        return SkPaintToGrPaintWithBlend(sdc, skPaint, ctm, blender, grPaint);
    } else {
        return SkPaintToGrPaint(sdc, skPaint, ctm, grPaint);
    }
}

bool init_mesh_child_effects(skgpu::ganesh::SurfaceDrawContext* sdc,
                             const SkMesh& mesh,
                             TArray<std::unique_ptr<GrFragmentProcessor>>* meshChildFPs) {
    GrFPArgs fpArgs(sdc, &sdc->colorInfo(), sdc->surfaceProps(), GrFPArgs::Scope::kRuntimeEffect);
    for (const SkRuntimeEffect::ChildPtr& child : mesh.children()) {
        auto [success, childFP] = GrFragmentProcessors::MakeChildFP(child, fpArgs);
        if (!success) {
            return false;
        }
        meshChildFPs->push_back(std::move(childFP));
    }
    return true;
}

inline bool use_shader(bool textureIsAlphaOnly, const SkPaint& paint) {
    return textureIsAlphaOnly && paint.getShader();
}

bool can_use_draw_texture(const SkPaint& paint, const SkSamplingOptions& sampling) {
    return skia_rs_ganesh_surface_can_use_draw_texture(
            paint.getColorFilter() != nullptr,
            paint.getShader() != nullptr,
            paint.getMaskFilter() != nullptr,
            paint.getImageFilter() != nullptr,
            paint.getBlender() != nullptr,
            sampling.isAniso(),
            sampling.useCubic,
            sampling.mipmap != SkMipmapMode::kNone);
}

SkPMColor4f texture_color(SkColor4f paintColor,
                          float entryAlpha,
                          GrColorType srcColorType,
                          const GrColorInfo& dstColorInfo) {
    if (GrColorTypeIsAlphaOnly(srcColorType)) {
        paintColor.fA *= entryAlpha;
        return SkColor4fPrepForDst(paintColor, dstColorInfo).premul();
    } else {
        float rgba[4];
        skia_rs_ganesh_surface_texture_color_non_alpha(paintColor.fA, entryAlpha, rgba);
        return {rgba[0], rgba[1], rgba[2], rgba[3]};
    }
}

void draw_texture(skgpu::ganesh::SurfaceDrawContext* sdc,
                  const GrClip* clip,
                  const SkMatrix& ctm,
                  const SkPaint& paint,
                  GrSamplerState::Filter filter,
                  const SkRect& srcRect,
                  const SkRect& dstRect,
                  const SkPoint dstClip[4],
                  GrQuadAAFlags aaFlags,
                  SkCanvas::SrcRectConstraint constraint,
                  GrSurfaceProxyView view,
                  const GrColorInfo& srcColorInfo) {
    if (GrColorTypeIsAlphaOnly(srcColorInfo.colorType())) {
        view.concatSwizzle(skgpu::Swizzle("aaaa"));
    }
    const GrColorInfo& dstInfo = sdc->colorInfo();
    auto textureXform = GrColorSpaceXform::Make(srcColorInfo, sdc->colorInfo());
    GrSurfaceProxy* proxy = view.proxy();
    if (skia_rs_ganesh_surface_promote_strict_constraint(
                constraint == SkCanvas::kStrict_SrcRectConstraint,
                proxy->isFunctionallyExact(),
                proxy->getBoundsRect(),
                srcRect)) {
        constraint = SkCanvas::kStrict_SrcRectConstraint;
    }

    SkPMColor4f color = texture_color(paint.getColor4f(), 1.f, srcColorInfo.colorType(), dstInfo);
    if (dstClip) {
        SkPoint srcQuad[4];
        GrMapRectPoints(dstRect, srcRect, dstClip, srcQuad, 4);
        sdc->drawTextureQuad(clip, std::move(view), srcColorInfo.colorType(),
                             srcColorInfo.alphaType(), filter, GrSamplerState::MipmapMode::kNone,
                             paint.getBlendMode_or(SkBlendMode::kSrcOver), color, srcQuad, dstClip,
                             aaFlags,
                             constraint == SkCanvas::kStrict_SrcRectConstraint ? &srcRect : nullptr,
                             ctm, std::move(textureXform));
    } else {
        sdc->drawTexture(clip, std::move(view), srcColorInfo.alphaType(), filter,
                         GrSamplerState::MipmapMode::kNone,
                         paint.getBlendMode_or(SkBlendMode::kSrcOver), color, srcRect, dstRect,
                         aaFlags, constraint, ctm, std::move(textureXform));
    }
}

}  // anonymous namespace

namespace skgpu::ganesh {

// ============================================================================
// Device
// ============================================================================

sk_sp<Device> Device::Make(GrRecordingContext* rContext,
                           GrColorType colorType,
                           sk_sp<GrSurfaceProxy> proxy,
                           sk_sp<SkColorSpace> colorSpace,
                           GrSurfaceOrigin origin,
                           const SkSurfaceProps& surfaceProps,
                           InitContents init) {
    auto sdc = SurfaceDrawContext::Make(
            rContext, colorType, std::move(proxy), std::move(colorSpace), origin, surfaceProps);
    return Device::Make(std::move(sdc), kPremul_SkAlphaType, init);
}

SkImageInfo Device::MakeInfo(SurfaceContext* sc, DeviceFlags flags) {
    SkColorType colorType = GrColorTypeToSkColorType(sc->colorInfo().colorType());
    return SkImageInfo::Make(sc->width(), sc->height(), colorType,
                             flags & DeviceFlags::kIsOpaque ? kOpaque_SkAlphaType
                                                            : kPremul_SkAlphaType,
                             sc->colorInfo().refColorSpace());
}

bool Device::CheckAlphaTypeAndGetFlags(SkAlphaType alphaType,
                                       InitContents init,
                                       DeviceFlags* flags) {
    uint32_t rawFlags = 0;
    bool ok = skia_rs_ganesh_surface_check_device_alpha_type(
            static_cast<int32_t>(alphaType), init == InitContents::kClear, &rawFlags);
    *flags = static_cast<DeviceFlags>(rawFlags);
    return ok;
}

sk_sp<Device> Device::Make(std::unique_ptr<SurfaceDrawContext> sdc,
                           SkAlphaType alphaType,
                           InitContents init) {
    if (!sdc) {
        return nullptr;
    }
    GrRecordingContext* rContext = sdc->recordingContext();
    if (rContext->abandoned()) {
        return nullptr;
    }
    SkColorType ct = GrColorTypeToSkColorType(sdc->colorInfo().colorType());
    DeviceFlags flags;
    if (!rContext->colorTypeSupportedAsSurface(ct) ||
        !CheckAlphaTypeAndGetFlags(alphaType, init, &flags)) {
        return nullptr;
    }
    return sk_sp<Device>(new Device(std::move(sdc), flags));
}

sk_sp<Device> Device::Make(GrRecordingContext* rContext,
                           skgpu::Budgeted budgeted,
                           const SkImageInfo& ii,
                           SkBackingFit fit,
                           int sampleCount,
                           skgpu::Mipmapped mipmapped,
                           GrProtected isProtected,
                           GrSurfaceOrigin origin,
                           const SkSurfaceProps& props,
                           InitContents init) {
    if (!rContext) {
        return nullptr;
    }
    auto sdc = SurfaceDrawContext::Make(rContext, SkColorTypeToGrColorType(ii.colorType()),
                                        ii.refColorSpace(), fit, ii.dimensions(), props,
                                        "MakeDevice", sampleCount, mipmapped, isProtected, origin,
                                        budgeted);
    return Device::Make(std::move(sdc), ii.alphaType(), init);
}

Device::Device(std::unique_ptr<SurfaceDrawContext> sdc, DeviceFlags flags)
        : SkDevice(MakeInfo(sdc.get(), flags), sdc->surfaceProps())
        , fContext(sk_ref_sp(sdc->recordingContext()))
        , fSubRunControl(sdc->recordingContext()->priv().getSubRunControl(
                  sdc->surfaceProps().isUseDeviceIndependentFonts()))
        , fSurfaceDrawContext(std::move(sdc))
        , fClip(SkIRect::MakeSize(fSurfaceDrawContext->dimensions()),
                &this->localToDevice(),
                skia_rs_ganesh_surface_force_aa_clip(fSurfaceDrawContext->numSamples(),
                                                     fSurfaceDrawContext->alwaysAntialias())) {
    if (flags & DeviceFlags::kNeedClear) {
        this->clearAll();
    }
}

Device::~Device() = default;

bool Device::onReadPixels(const SkPixmap& pm, int x, int y) {
    ASSERT_SINGLE_OWNER
    auto dContext = fContext->asDirectContext();
    if (!dContext || !SkImageInfoValidConversion(pm.info(), this->imageInfo())) {
        return false;
    }
    return fSurfaceDrawContext->readPixels(dContext, pm, {x, y});
}

bool Device::onWritePixels(const SkPixmap& pm, int x, int y) {
    ASSERT_SINGLE_OWNER
    auto dContext = fContext->asDirectContext();
    if (!dContext || !SkImageInfoValidConversion(this->imageInfo(), pm.info())) {
        return false;
    }
    return fSurfaceDrawContext->writePixels(dContext, pm, {x, y});
}

bool Device::onAccessPixels(SkPixmap*) {
    ASSERT_SINGLE_OWNER
    return false;
}

SurfaceDrawContext* Device::surfaceDrawContext() {
    ASSERT_SINGLE_OWNER
    return fSurfaceDrawContext.get();
}

const SurfaceDrawContext* Device::surfaceDrawContext() const {
    ASSERT_SINGLE_OWNER
    return fSurfaceDrawContext.get();
}

SurfaceFillContext* Device::surfaceFillContext() {
    ASSERT_SINGLE_OWNER
    return fSurfaceDrawContext.get();
}

void Device::clearAll() {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "clearAll", fContext.get());
    SkIRect rect = SkIRect::MakeWH(this->width(), this->height());
    fSurfaceDrawContext->clearAtLeast(rect, SK_PMColor4fTRANSPARENT);
}

void Device::clipPath(const SkPath& path, SkClipOp op, bool aa) {
#if defined(GPU_TEST_UTILS)
    if (fContext->priv().options().fAllPathsVolatile && !path.isVolatile()) {
        this->clipPath(SkPath(path).setIsVolatile(true), op, aa);
        return;
    }
#endif
    SkASSERT(op == SkClipOp::kIntersect || op == SkClipOp::kDifference);
    fClip.clipPath(this->localToDevice(), path, GrAA(aa), op);
}

void Device::clipRegion(const SkRegion& globalRgn, SkClipOp op) {
    SkASSERT(op == SkClipOp::kIntersect || op == SkClipOp::kDifference);
    GrAA aa = GrAA(fSurfaceDrawContext->alwaysAntialias());
    if (globalRgn.isEmpty()) {
        fClip.clipRect(SkMatrix::I(), SkRect::MakeEmpty(), aa, op);
    } else if (globalRgn.isRect()) {
        fClip.clipRect(this->globalToDevice().asM33(), SkRect::Make(globalRgn.getBounds()), aa, op);
    } else {
        SkPath path = globalRgn.getBoundaryPath();
        fClip.clipPath(this->globalToDevice().asM33(), path, aa, op);
    }
}

void Device::android_utils_clipAsRgn(SkRegion* region) const {
    SkIRect bounds = fClip.getConservativeBounds();
    region->setRect(bounds);
    const SkRegion deviceBounds(bounds);
    for (const ClipStack::Element& e : fClip) {
        SkRegion tmp;
        if (e.fShape.isRect() && e.fLocalToDevice.isIdentity()) {
            tmp.setRect(e.fShape.rect().roundOut());
        } else {
            SkPath tmpPath = e.fShape.asPath().makeTransform(e.fLocalToDevice);
            tmp.setPath(tmpPath, deviceBounds);
        }
        region->op(tmp, (SkRegion::Op)e.fOp);
    }
}

bool Device::isClipAntiAliased() const {
    for (const ClipStack::Element& e : fClip) {
        if (e.fAA == GrAA::kYes) {
            return true;
        }
        SkASSERT(!fSurfaceDrawContext->alwaysAntialias());
    }
    return false;
}

void Device::drawPaint(const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawPaint", fContext.get());
    GrPaint grPaint;
    if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
        return;
    }
    fSurfaceDrawContext->drawPaint(this->clip(), std::move(grPaint), this->localToDevice());
}

void Device::drawPoints(SkCanvas::PointMode mode, SkSpan<const SkPoint> pts, const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawPoints", fContext.get());
    SkScalar width = paint.getStrokeWidth();
    if (width < 0) {
        return;
    }

    const size_t count = pts.size();
    if (!paint.getImageFilter() && !paint.getMaskFilter()) {
        auto bounds = SkRect::Bounds(pts);
        if (!bounds || paint.nothingToDraw()) {
            return;
        }
        SkRect devBounds = SkMatrixPriv::MapRect(this->localToDevice44(), bounds.value());
        if (!devBounds.isFinite()) {
            return;
        }
    }

    GrAA aa = fSurfaceDrawContext->chooseAA(paint);

    if (count == 2 && mode == SkCanvas::kLines_PointMode) {
        if (paint.getPathEffect()) {
            GrPaint grPaint;
            if (SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
                SkPath path = SkPath::Line(pts[0], pts[1]);
                path.setIsVolatile(true);
                fSurfaceDrawContext->drawPath(this->clip(), std::move(grPaint), aa,
                                              this->localToDevice(), path,
                                              GrStyle(paint, SkPaint::kStroke_Style));
            }
            return;
        }
        if (!paint.getMaskFilter() && paint.getStrokeWidth() > 0 &&
            paint.getStrokeCap() != SkPaint::kRound_Cap) {
            GrPaint grPaint;
            if (SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
                fSurfaceDrawContext->drawStrokedLine(this->clip(), std::move(grPaint), aa,
                                                     this->localToDevice(), pts.data(),
                                                     SkStrokeRec(paint, SkPaint::kStroke_Style));
            }
            return;
        }
    }

    const GrCaps* caps = fContext->priv().caps();
    SkScalar scales[2] = {0.0f, 0.0f};
    bool hasScales = this->localToDevice().getMinMaxScales(scales);
    bool isHairline = skia_rs_ganesh_surface_is_hairline_points_draw(
            width, hasScales, scales[0], scales[1],
            mode == SkCanvas::kLines_PointMode || mode == SkCanvas::kPolygon_PointMode,
            caps->avoidLineDraws());

    if (!isHairline || paint.getPathEffect() || paint.getMaskFilter() ||
        fSurfaceDrawContext->chooseAAType(aa) == GrAAType::kCoverage) {
        SkRasterClip rc(this->devClipBounds());
        skcpu::Draw draw;
        draw.fDst = SkPixmap(SkImageInfo::MakeUnknown(this->width(), this->height()), nullptr, 0);
        draw.fCTM = &this->localToDevice();
        draw.fRC = &rc;
        draw.drawDevicePoints(mode, pts, paint, this);
        return;
    }

    GrPaint grPaint;
    if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
        return;
    }

    static constexpr SkVertices::VertexMode kIgnoredMode = SkVertices::kTriangles_VertexMode;
    sk_sp<SkVertices> vertices =
            SkVertices::MakeCopy(kIgnoredMode, SkToS32(count), pts.data(), nullptr, nullptr);
    GrPrimitiveType primitiveType = point_mode_to_primitive_type(mode);
    fSurfaceDrawContext->drawVertices(
            this->clip(), std::move(grPaint), this->localToDevice(), std::move(vertices),
            &primitiveType);
}

void Device::drawRect(const SkRect& rect, const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawRect", fContext.get());
    GrStyle style(paint);
    if (paint.getMaskFilter() || paint.getPathEffect()) {
        GrStyledShape shape(rect, style);
        GrBlurUtils::DrawShapeWithMaskFilter(
                fContext.get(), fSurfaceDrawContext.get(), this->clip(), paint,
                this->localToDevice(), shape);
        return;
    }
    GrPaint grPaint;
    if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
        return;
    }
    fSurfaceDrawContext->drawRect(this->clip(), std::move(grPaint),
                                  fSurfaceDrawContext->chooseAA(paint), this->localToDevice(), rect,
                                  &style);
}

void Device::drawEdgeAAQuad(const SkRect& rect,
                            const SkPoint clip[4],
                            SkCanvas::QuadAAFlags aaFlags,
                            const SkColor4f& color,
                            SkBlendMode mode) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawEdgeAAQuad", fContext.get());
    SkPMColor4f dstColor = SkColor4fPrepForDst(color, fSurfaceDrawContext->colorInfo()).premul();
    GrPaint grPaint;
    grPaint.setColor4f(dstColor);
    if (mode != SkBlendMode::kSrcOver) {
        grPaint.setXPFactory(GrXPFactory::FromBlendMode(mode));
    }
    if (clip) {
        fSurfaceDrawContext->fillQuadWithEdgeAA(
                this->clip(), std::move(grPaint), SkToGrQuadAAFlags(aaFlags),
                this->localToDevice(), clip, nullptr);
    } else {
        fSurfaceDrawContext->fillRectWithEdgeAA(
                this->clip(), std::move(grPaint), SkToGrQuadAAFlags(aaFlags),
                this->localToDevice(), rect);
    }
}

void Device::drawRRect(const SkRRect& rrect, const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawRRect", fContext.get());
    auto mf = paint.getMaskFilter();
    if (mf && GrFragmentProcessors::IsSupported(mf)) {
        mf = nullptr;
    }
    GrStyle style(paint);
    if (mf || style.pathEffect()) {
        GrStyledShape shape(rrect, style);
        GrBlurUtils::DrawShapeWithMaskFilter(
                fContext.get(), fSurfaceDrawContext.get(), this->clip(), paint,
                this->localToDevice(), shape);
        return;
    }
    SkASSERT(!style.pathEffect());
    GrPaint grPaint;
    if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
        return;
    }
    fSurfaceDrawContext->drawRRect(this->clip(), std::move(grPaint),
                                   fSurfaceDrawContext->chooseAA(paint), this->localToDevice(),
                                   rrect, style);
}

void Device::drawDRRect(const SkRRect& outer, const SkRRect& inner, const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawDRRect", fContext.get());
    if (outer.isEmpty()) {
        return;
    }
    if (inner.isEmpty()) {
        return this->drawRRect(outer, paint);
    }
    SkStrokeRec stroke(paint);
    if (stroke.isFillStyle() && !paint.getMaskFilter() && !paint.getPathEffect()) {
        if (auto fp = make_inverse_rrect_fp(this->localToDevice(), inner,
                                            fSurfaceDrawContext->chooseAA(paint),
                                            *fSurfaceDrawContext->caps()->shaderCaps())) {
            GrPaint grPaint;
            if (!SkPaintToGrPaint(
                        fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
                return;
            }
            SkASSERT(!grPaint.hasCoverageFragmentProcessor());
            grPaint.setCoverageFragmentProcessor(std::move(fp));
            fSurfaceDrawContext->drawRRect(this->clip(), std::move(grPaint),
                                           fSurfaceDrawContext->chooseAA(paint),
                                           this->localToDevice(), outer, GrStyle());
            return;
        }
    }

    auto path = SkPathBuilder(SkPathFillType::kEvenOdd)
                        .addRRect(outer)
                        .addRRect(inner)
                        .detach();
    path.setIsVolatile(true);
    GrStyledShape shape(path, paint);
    GrBlurUtils::DrawShapeWithMaskFilter(
            fContext.get(), fSurfaceDrawContext.get(), this->clip(), paint, this->localToDevice(),
            shape);
}

void Device::drawRegion(const SkRegion& region, const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    if (paint.getMaskFilter()) {
        SkPath path = region.getBoundaryPath();
        path.setIsVolatile(true);
        return this->drawPath(path, paint);
    }
    GrPaint grPaint;
    if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
        return;
    }
    fSurfaceDrawContext->drawRegion(this->clip(), std::move(grPaint),
                                    fSurfaceDrawContext->chooseAA(paint), this->localToDevice(),
                                    region, GrStyle(paint));
}

void Device::drawOval(const SkRect& oval, const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawOval", fContext.get());
    if (paint.getMaskFilter()) {
        SkRRect rr = SkRRect::MakeOval(oval);
        return this->drawRRect(rr, paint);
    }
    GrPaint grPaint;
    if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
        return;
    }
    fSurfaceDrawContext->drawOval(this->clip(), std::move(grPaint),
                                  fSurfaceDrawContext->chooseAA(paint), this->localToDevice(), oval,
                                  GrStyle(paint));
}

void Device::drawArc(const SkArc& arc, const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawArc", fContext.get());
    if (paint.getMaskFilter()) {
        this->SkDevice::drawArc(arc, paint);
        return;
    }
    GrPaint grPaint;
    if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
        return;
    }
    fSurfaceDrawContext->drawArc(this->clip(), std::move(grPaint),
                                 fSurfaceDrawContext->chooseAA(paint), this->localToDevice(), arc,
                                 GrStyle(paint));
}

void Device::drawPath(const SkPath& origSrcPath, const SkPaint& paint) {
#if defined(GPU_TEST_UTILS)
    if (fContext->priv().options().fAllPathsVolatile && !origSrcPath.isVolatile()) {
        this->drawPath(SkPath(origSrcPath).setIsVolatile(true), paint);
        return;
    }
#endif
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawPath", fContext.get());
    if (!paint.getMaskFilter()) {
        GrPaint grPaint;
        if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
            return;
        }
        fSurfaceDrawContext->drawPath(this->clip(), std::move(grPaint),
                                      fSurfaceDrawContext->chooseAA(paint), this->localToDevice(),
                                      origSrcPath, GrStyle(paint));
        return;
    }
    GrStyledShape shape(origSrcPath, paint);
    GrBlurUtils::DrawShapeWithMaskFilter(
            fContext.get(), fSurfaceDrawContext.get(), this->clip(), paint, this->localToDevice(),
            shape);
}

sk_sp<skif::Backend> Device::createImageFilteringBackend(const SkSurfaceProps& surfaceProps,
                                                         SkColorType colorType) const {
    return skif::MakeGaneshBackend(fContext, fSurfaceDrawContext->origin(), surfaceProps, colorType);
}

sk_sp<SkSpecialImage> Device::snapSpecial(const SkIRect& subset, bool forceCopy) {
    ASSERT_SINGLE_OWNER
    auto sdc = fSurfaceDrawContext.get();
    if (sdc->wrapsVkSecondaryCB()) {
        return nullptr;
    }
    SkASSERT(sdc->asSurfaceProxy());

    SkIRect finalSubset = subset;
    GrSurfaceProxyView view = sdc->readSurfaceView();
    if (forceCopy || !view.asTextureProxy()) {
        view = GrSurfaceProxyView::Copy(fContext.get(), std::move(view), skgpu::Mipmapped::kNo,
                                        subset, SkBackingFit::kApprox, skgpu::Budgeted::kYes,
                                        "Device_SnapSpecial");
        if (!view) {
            return nullptr;
        }
        finalSubset = SkIRect::MakeSize(view.dimensions());
    }

    return SkSpecialImages::MakeDeferredFromGpu(fContext.get(), finalSubset,
                                                kNeedNewImageUniqueID_SpecialImage, std::move(view),
                                                GrColorInfo(this->imageInfo().colorInfo()),
                                                this->surfaceProps());
}

sk_sp<SkSpecialImage> Device::snapSpecialScaled(const SkIRect& subset, const SkISize& dstDims) {
    ASSERT_SINGLE_OWNER
    auto sdc = fSurfaceDrawContext.get();
    if (sdc->wrapsVkSecondaryCB()) {
        return nullptr;
    }
    SkASSERT(sdc->asSurfaceProxy());

    auto scaledContext = sdc->rescale(sdc->imageInfo().makeDimensions(dstDims), sdc->origin(),
                                      subset, RescaleGamma::kSrc, RescaleMode::kLinear);
    if (!scaledContext) {
        return nullptr;
    }

    return SkSpecialImages::MakeDeferredFromGpu(fContext.get(), SkIRect::MakeSize(dstDims),
                                                kNeedNewImageUniqueID_SpecialImage,
                                                scaledContext->readSurfaceView(),
                                                GrColorInfo(this->imageInfo().colorInfo()),
                                                this->surfaceProps());
}

void Device::drawDevice(SkDevice* device,
                        const SkSamplingOptions& sampling,
                        const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawDevice", fContext.get());
    this->SkDevice::drawDevice(device, sampling, paint);
}

void Device::drawImageRect(const SkImage* image,
                           const SkRect* src,
                           const SkRect& dst,
                           const SkSamplingOptions& sampling,
                           const SkPaint& paint,
                           SkCanvas::SrcRectConstraint constraint) {
    ASSERT_SINGLE_OWNER
    GrAA aa = fSurfaceDrawContext->chooseAA(paint);
    SkCanvas::QuadAAFlags aaFlags =
            (aa == GrAA::kYes) ? SkCanvas::kAll_QuadAAFlags : SkCanvas::kNone_QuadAAFlags;
    this->drawImageQuadDirect(
            image, src ? *src : SkRect::MakeIWH(image->width(), image->height()), dst, nullptr,
            aaFlags, nullptr, sampling, paint, constraint);
}

bool Device::drawAsTiledImageRect(SkCanvas* canvas,
                                  const SkImage* image,
                                  const SkRect* src,
                                  const SkRect& dst,
                                  const SkSamplingOptions& sampling,
                                  const SkPaint& paint,
                                  SkCanvas::SrcRectConstraint constraint) {
    GrRecordingContext* rCtx = canvas->recordingContext();
    if (!rCtx) {
        return false;
    }
    ASSERT_SINGLE_OWNER

    GrAA aa = fSurfaceDrawContext->chooseAA(paint);
    SkCanvas::QuadAAFlags aaFlags =
            (aa == GrAA::kYes) ? SkCanvas::kAll_QuadAAFlags : SkCanvas::kNone_QuadAAFlags;

    size_t cacheSize = 0;
    if (auto dCtx = GrAsDirectContext(rCtx)) {
        cacheSize = dCtx->getResourceCacheLimit();
    }
    size_t maxTextureSize = rCtx->maxTextureSize();
#if defined(GPU_TEST_UTILS)
    if (gOverrideMaxTextureSizeGanesh) {
        maxTextureSize = gOverrideMaxTextureSizeGanesh;
    }
    gNumTilesDrawnGanesh.store(0, std::memory_order_relaxed);
#endif

    [[maybe_unused]] auto [wasTiled, numTiles] = TiledTextureUtils::DrawAsTiledImageRect(
            canvas,
            image,
            src ? *src : SkRect::MakeIWH(image->width(), image->height()),
            dst,
            aaFlags,
            sampling,
            &paint,
            constraint,
            rCtx->priv().options().fSharpenMipmappedTextures,
            cacheSize,
            maxTextureSize,
            !rCtx->priv().caps()->shaderCaps()->fHasLowFragmentPrecision);
#if defined(GPU_TEST_UTILS)
    gNumTilesDrawnGanesh.store(numTiles, std::memory_order_relaxed);
#endif
    return wasTiled;
}

void Device::drawViewLattice(GrSurfaceProxyView view,
                             const GrColorInfo& info,
                             std::unique_ptr<SkLatticeIter> iter,
                             const SkRect& dst,
                             SkFilterMode filter,
                             const SkPaint& origPaint) {
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawViewLattice", fContext.get());
    SkASSERT(view);

    SkTCopyOnFirstWrite<SkPaint> paint(&origPaint);
    if (skia_rs_ganesh_surface_strip_lattice_rgb(info.isAlphaOnly(), paint->getColor())) {
        paint.writable()->setColor(SkColorSetARGB(origPaint.getAlpha(), 0xFF, 0xFF, 0xFF));
    }
    GrPaint grPaint;
    if (!SkPaintToGrPaintReplaceShader(
                fSurfaceDrawContext.get(), *paint, this->localToDevice(), nullptr, &grPaint)) {
        return;
    }
    if (info.isAlphaOnly()) {
        view.concatSwizzle(skgpu::Swizzle("aaaa"));
    }
    auto csxf = GrColorSpaceXform::Make(info, fSurfaceDrawContext->colorInfo());
    fSurfaceDrawContext->drawImageLattice(this->clip(), std::move(grPaint), this->localToDevice(),
                                          std::move(view), info.alphaType(), std::move(csxf),
                                          filter, std::move(iter), dst);
}

void Device::drawImageLattice(const SkImage* image,
                              const SkCanvas::Lattice& lattice,
                              const SkRect& dst,
                              SkFilterMode filter,
                              const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    auto iter = std::make_unique<SkLatticeIter>(lattice, dst);
    auto [view, ct] = skgpu::ganesh::AsView(
            this->recordingContext(), image, skgpu::Mipmapped::kNo, this->targetProxy());
    if (view) {
        GrColorInfo colorInfo(ct, image->alphaType(), image->refColorSpace());
        this->drawViewLattice(
                std::move(view), std::move(colorInfo), std::move(iter), dst, filter, paint);
    }
}

void Device::drawVertices(const SkVertices* vertices,
                          sk_sp<SkBlender> blender,
                          const SkPaint& paint,
                          bool skipColorXform) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawVertices", fContext.get());
    SkASSERT(vertices);
#ifdef SK_LEGACY_IGNORE_DRAW_VERTICES_BLEND_WITH_NO_SHADER
    if (!paint.getShader()) {
        blender = SkBlender::Mode(SkBlendMode::kDst);
    }
#endif
    SkVerticesPriv info(vertices->priv());
    GrPaint grPaint;
    if (!init_vertices_paint(fSurfaceDrawContext.get(), paint, this->localToDevice(), blender.get(),
                             info.hasColors(), &grPaint)) {
        return;
    }
    fSurfaceDrawContext->drawVertices(this->clip(), std::move(grPaint), this->localToDevice(),
                                      sk_ref_sp(const_cast<SkVertices*>(vertices)), nullptr,
                                      skipColorXform);
}

void Device::drawMesh(const SkMesh& mesh, sk_sp<SkBlender> blender, const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawMesh", fContext.get());
    if (!mesh.isValid()) {
        return;
    }
    GrPaint grPaint;
    if (!init_vertices_paint(fSurfaceDrawContext.get(), paint, this->localToDevice(), blender.get(),
                             SkMeshSpecificationPriv::HasColors(*mesh.spec()), &grPaint)) {
        return;
    }
    TArray<std::unique_ptr<GrFragmentProcessor>> meshChildFPs;
    if (!init_mesh_child_effects(fSurfaceDrawContext.get(), mesh, &meshChildFPs)) {
        return;
    }
    fSurfaceDrawContext->drawMesh(
            this->clip(), std::move(grPaint), this->localToDevice(), mesh, std::move(meshChildFPs));
}

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
void Device::drawShadow(SkCanvas* canvas, const SkPath& path, const SkDrawShadowRec& rec) {
#if defined(GPU_TEST_UTILS)
    if (fContext->priv().options().fAllPathsVolatile && !path.isVolatile()) {
        this->drawShadow(canvas, SkPath(path).setIsVolatile(true), rec);
        return;
    }
#endif
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawShadow", fContext.get());
    if (!fSurfaceDrawContext->drawFastShadow(this->clip(), this->localToDevice(), path, rec)) {
        this->SkDevice::drawShadow(canvas, path, rec);
    }
}
#endif

void Device::drawAtlas(SkSpan<const SkRSXform> xform,
                       SkSpan<const SkRect> texRect,
                       SkSpan<const SkColor> colors,
                       sk_sp<SkBlender> blender,
                       const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawAtlas", fContext.get());
    GrPaint grPaint;
    if (!colors.empty()) {
        if (!SkPaintToGrPaintWithBlend(
                    fSurfaceDrawContext.get(), paint, this->localToDevice(), blender.get(),
                    &grPaint)) {
            return;
        }
    } else {
        if (!SkPaintToGrPaint(fSurfaceDrawContext.get(), paint, this->localToDevice(), &grPaint)) {
            return;
        }
    }
    fSurfaceDrawContext->drawAtlas(
            this->clip(), std::move(grPaint), this->localToDevice(), xform, texRect, colors);
}

void Device::onDrawGlyphRunList(SkCanvas* canvas,
                                const sktext::GlyphRunList& glyphRunList,
                                const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    GR_CREATE_TRACE_MARKER_CONTEXT("skgpu::ganesh::Device", "drawGlyphRunList", fContext.get());
    SkASSERT(!glyphRunList.hasRSXForm());
    if (glyphRunList.blob() == nullptr) {
        auto slug = this->convertGlyphRunListToSlug(glyphRunList, paint);
        if (slug != nullptr) {
            this->drawSlug(canvas, slug.get(), paint);
        }
    } else {
        fSurfaceDrawContext->drawGlyphRunList(canvas, this->clip(), this->localToDevice(),
                                              glyphRunList, this->strikeDeviceInfo(), paint);
    }
}

void Device::drawDrawable(SkCanvas* canvas, SkDrawable* drawable, const SkMatrix* matrix) {
    ASSERT_SINGLE_OWNER
    GrBackendApi api = this->recordingContext()->backend();
    if (GrBackendApi::kVulkan == api) {
        const SkMatrix& ctm = this->localToDevice();
        const SkMatrix& combinedMatrix = matrix ? SkMatrix::Concat(ctm, *matrix) : ctm;
        std::unique_ptr<SkDrawable::GpuDrawHandler> gpuDraw = drawable->snapGpuDrawHandler(
                api, combinedMatrix, this->devClipBounds(), this->imageInfo());
        if (gpuDraw) {
            fSurfaceDrawContext->drawDrawable(
                    std::move(gpuDraw), combinedMatrix.mapRect(drawable->getBounds()));
            return;
        }
    }
    this->SkDevice::drawDrawable(canvas, drawable, matrix);
}

GrSurfaceProxyView Device::readSurfaceView() { return this->surfaceFillContext()->readSurfaceView(); }
GrRenderTargetProxy* Device::targetProxy() { return this->readSurfaceView().asRenderTargetProxy(); }

bool Device::wait(int numSemaphores,
                  const GrBackendSemaphore* waitSemaphores,
                  bool deleteSemaphoresAfterWait) {
    ASSERT_SINGLE_OWNER
    return fSurfaceDrawContext->waitOnSemaphores(
            numSemaphores, waitSemaphores, deleteSemaphoresAfterWait);
}

void Device::discard() { fSurfaceDrawContext->discard(); }
void Device::resolveMSAA() { fSurfaceDrawContext->resolveMSAA(); }

bool Device::replaceBackingProxy(SkSurface::ContentChangeMode mode,
                                 sk_sp<GrRenderTargetProxy> newRTP,
                                 GrColorType grColorType,
                                 sk_sp<SkColorSpace> colorSpace,
                                 GrSurfaceOrigin origin,
                                 const SkSurfaceProps& props) {
    auto sdc = SurfaceDrawContext::Make(
            fContext.get(), grColorType, std::move(newRTP), std::move(colorSpace), origin, props);
    if (!sdc) {
        return false;
    }
    SkASSERT(sdc->dimensions() == fSurfaceDrawContext->dimensions());
    SkASSERT(sdc->numSamples() == fSurfaceDrawContext->numSamples());
    SkASSERT(sdc->asSurfaceProxy()->priv().isExact());
    if (mode == SkSurface::kRetain_ContentChangeMode) {
        if (fContext->abandoned()) {
            return false;
        }
        SkASSERT(fSurfaceDrawContext->asTextureProxy());
        SkAssertResult(sdc->blitTexture(fSurfaceDrawContext->readSurfaceView(),
                                        SkIRect::MakeWH(this->width(), this->height()),
                                        SkIPoint::Make(0, 0)));
    }
    fSurfaceDrawContext = std::move(sdc);
    return true;
}

bool Device::replaceBackingProxy(SkSurface::ContentChangeMode mode) {
    ASSERT_SINGLE_OWNER
    const SkImageInfo& ii = this->imageInfo();
    GrRenderTargetProxy* oldRTP = this->targetProxy();
    GrSurfaceProxyView oldView = this->readSurfaceView();

    auto grColorType = SkColorTypeToGrColorType(ii.colorType());
    auto format = fContext->priv().caps()->getDefaultBackendFormat(grColorType, GrRenderable::kYes);
    if (!format.isValid()) {
        return false;
    }

    GrProxyProvider* proxyProvider = fContext->priv().proxyProvider();
    sk_sp<GrTextureProxy> proxy = proxyProvider->createProxy(
            format, ii.dimensions(), GrRenderable::kYes, oldRTP->numSamples(), oldView.mipmapped(),
            SkBackingFit::kExact, oldRTP->isBudgeted(), oldRTP->isProtected(),
            "BaseDevice_ReplaceBackingProxy");
    if (!proxy) {
        return false;
    }

    return this->replaceBackingProxy(mode, sk_ref_sp(proxy->asRenderTargetProxy()), grColorType,
                                     ii.refColorSpace(), oldView.origin(), this->surfaceProps());
}

void Device::asyncRescaleAndReadPixels(const SkImageInfo& info,
                                       const SkIRect& srcRect,
                                       RescaleGamma rescaleGamma,
                                       RescaleMode rescaleMode,
                                       ReadPixelsCallback callback,
                                       ReadPixelsContext callbackContext) {
    auto* sdc = fSurfaceDrawContext.get();
    auto dContext = sdc->recordingContext()->asDirectContext();
    if (!dContext) {
        callback(callbackContext, nullptr);
        return;
    }
    sdc->asyncRescaleAndReadPixels(
            dContext, info, srcRect, rescaleGamma, rescaleMode, callback, callbackContext);
}

void Device::asyncRescaleAndReadPixelsYUV420(SkYUVColorSpace yuvColorSpace,
                                             bool readAlpha,
                                             sk_sp<SkColorSpace> dstColorSpace,
                                             const SkIRect& srcRect,
                                             SkISize dstSize,
                                             RescaleGamma rescaleGamma,
                                             RescaleMode rescaleMode,
                                             ReadPixelsCallback callback,
                                             ReadPixelsContext callbackContext) {
    auto* sdc = fSurfaceDrawContext.get();
    auto dContext = sdc->recordingContext()->asDirectContext();
    if (!dContext) {
        callback(callbackContext, nullptr);
        return;
    }
    sdc->asyncRescaleAndReadPixelsYUV420(dContext, yuvColorSpace, readAlpha,
                                         std::move(dstColorSpace), srcRect, dstSize, rescaleGamma,
                                         rescaleMode, callback, callbackContext);
}

sk_sp<SkDevice> Device::createDevice(const CreateInfo& cinfo, const SkPaint*) {
    ASSERT_SINGLE_OWNER
    SkSurfaceProps props = this->surfaceProps().cloneWithPixelGeometry(cinfo.fPixelGeometry);
    SkASSERT(cinfo.fInfo.colorType() != kRGBA_1010102_SkColorType);

    auto sdc = SurfaceDrawContext::MakeWithFallback(
            fContext.get(), SkColorTypeToGrColorType(cinfo.fInfo.colorType()),
            cinfo.fInfo.refColorSpace(), SkBackingFit::kApprox, cinfo.fInfo.dimensions(), props,
            fSurfaceDrawContext->numSamples(), skgpu::Mipmapped::kNo,
            fSurfaceDrawContext->asSurfaceProxy()->isProtected(), fSurfaceDrawContext->origin(),
            skgpu::Budgeted::kYes);
    if (!sdc) {
        return nullptr;
    }
    InitContents init = cinfo.fInfo.isOpaque() ? InitContents::kUninit : InitContents::kClear;
    return Device::Make(std::move(sdc), cinfo.fInfo.alphaType(), init);
}

sk_sp<SkSurface> Device::makeSurface(const SkImageInfo& info, const SkSurfaceProps& props) {
    ASSERT_SINGLE_OWNER
    static const skgpu::Budgeted kBudgeted = skgpu::Budgeted::kNo;
    bool isProtected = this->targetProxy()->isProtected() == GrProtected::kYes;
    return SkSurfaces::RenderTarget(fContext.get(), kBudgeted, info,
                                    fSurfaceDrawContext->numSamples(),
                                    fSurfaceDrawContext->origin(), &props, false, isProtected);
}

bool Device::android_utils_clipWithStencil() {
    SkRegion clipRegion;
    this->android_utils_clipAsRgn(&clipRegion);
    if (clipRegion.isEmpty()) {
        return false;
    }
    auto sdc = fSurfaceDrawContext.get();
    SkASSERT(sdc);
    GrPaint grPaint;
    grPaint.setXPFactory(GrDisableColorXPFactory::Get());
    static constexpr GrUserStencilSettings kDrawToStencil(
            GrUserStencilSettings::StaticInit<0x1, GrUserStencilTest::kAlways, 0x1,
                                              GrUserStencilOp::kReplace,
                                              GrUserStencilOp::kReplace, 0x1>());
    GrAA aa = GrAA(fSurfaceDrawContext->alwaysAntialias());
    sdc->drawRegion(
            nullptr, std::move(grPaint), aa, SkMatrix::I(), clipRegion, GrStyle::SimpleFill(),
            &kDrawToStencil);
    return true;
}

SkStrikeDeviceInfo Device::strikeDeviceInfo() const {
    return {this->surfaceProps(), this->scalerContextFlags(), &fSubRunControl};
}

sk_sp<sktext::gpu::Slug> Device::convertGlyphRunListToSlug(
        const sktext::GlyphRunList& glyphRunList, const SkPaint& paint) {
    return sktext::gpu::SlugImpl::Make(this->localToDevice(), glyphRunList, paint,
                                       this->strikeDeviceInfo(),
                                       SkStrikeCache::GlobalStrikeCache());
}

void Device::drawSlug(SkCanvas* canvas, const sktext::gpu::Slug* slug, const SkPaint& paint) {
    SkASSERT(canvas);
    SkASSERT(slug);
    const sktext::gpu::SlugImpl* slugImpl = static_cast<const sktext::gpu::SlugImpl*>(slug);
    if (!slugImpl->canDraw(
                this->localToDevice(), fContext->priv().options().fSupportBilerpFromGlyphAtlas)) {
        return;
    }
    auto atlasDelegate = [&](const sktext::gpu::AtlasSubRun* subRun,
                             SkPoint drawOrigin,
                             const SkPaint& runPaint,
                             sk_sp<SkRefCnt> subRunStorage,
                             sktext::gpu::RendererData) {
        auto [drawingClip, op] = AtlasTextOp::Make(fSurfaceDrawContext.get(), subRun, this->clip(),
                                                   this->localToDevice(), drawOrigin, runPaint,
                                                   std::move(subRunStorage));
        if (op != nullptr) {
            fSurfaceDrawContext->addDrawOp(drawingClip, std::move(op));
        }
    };
    slugImpl->subRuns()->draw(canvas, slugImpl->origin(), paint, slugImpl, atlasDelegate);
}

// ============================================================================
// Device_drawTexture
// ============================================================================

void Device::drawEdgeAAImage(const SkImage* image,
                             const SkRect& src,
                             const SkRect& dst,
                             const SkPoint dstClip[4],
                             SkCanvas::QuadAAFlags canvasAAFlags,
                             const SkMatrix& localToDevice,
                             const SkSamplingOptions& sampling,
                             const SkPaint& paint,
                             SkCanvas::SrcRectConstraint constraint,
                             const SkMatrix& srcToDst,
                             SkTileMode tm) {
    GrRecordingContext* rContext = fContext.get();
    SurfaceDrawContext* sdc = fSurfaceDrawContext.get();
    const GrClip* clip = this->clip();

    GrQuadAAFlags aaFlags = SkToGrQuadAAFlags(canvasAAFlags);
    auto ib = as_IB(image);
    if (tm == SkTileMode::kClamp && !ib->isYUVA() && can_use_draw_texture(paint, sampling)) {
        auto [view, ct] = skgpu::ganesh::AsView(
                rContext, image, skgpu::Mipmapped::kNo, this->targetProxy());
        if (!view) {
            return;
        }
        GrColorInfo info(image->imageInfo().colorInfo());
        info = info.makeColorType(ct);
        draw_texture(sdc, clip, localToDevice, paint, sampling.filter, src, dst, dstClip, aaFlags,
                     constraint, std::move(view), info);
        return;
    }

    const SkMaskFilter* mf = paint.getMaskFilter();
    bool canUseTextureCoordsAsLocalCoords = !use_shader(image->isAlphaOnly(), paint) && !mf;
    if (GrFragmentProcessors::IsSupported(mf)) {
        mf = nullptr;
    }

    bool restrictToSubset = SkCanvas::kStrict_SrcRectConstraint == constraint;
    bool coordsAllInsideSrcRect = aaFlags == GrQuadAAFlags::kNone && !mf &&
                                  !sdc->alwaysAntialias() &&
                                  sdc->chooseAAType(GrAA::kNo) == GrAAType::kNone &&
                                  !this->isClipAntiAliased();

    if (sampling.isAniso() && !sampling.useCubic && sampling.filter == SkFilterMode::kLinear &&
        restrictToSubset && sampling.mipmap == SkMipmapMode::kNone && coordsAllInsideSrcRect &&
        !ib->isYUVA()) {
        SkMatrix combinedMatrix;
        combinedMatrix.setConcat(localToDevice, srcToDst);
        float m9[9];
        combinedMatrix.get9(m9);
        if (skia_rs_ganesh_surface_can_ignore_linear_subset(src, m9, sdc->numSamples())) {
            restrictToSubset = false;
        }
    }

    SkMatrix textureMatrix;
    if (canUseTextureCoordsAsLocalCoords) {
        textureMatrix = SkMatrix::I();
    } else {
        if (auto inv = srcToDst.invert()) {
            textureMatrix = *inv;
        } else {
            return;
        }
    }
    const SkRect* subset = restrictToSubset ? &src : nullptr;
    const SkRect* domain = coordsAllInsideSrcRect ? &src : nullptr;
    std::pair tileModes{tm, tm};
    std::unique_ptr<GrFragmentProcessor> fp = skgpu::ganesh::AsFragmentProcessor(
            sdc, image, sampling, tileModes, textureMatrix, subset, domain);
    fp = GrColorSpaceXformEffect::Make(
            std::move(fp), image->imageInfo().colorInfo(), sdc->colorInfo());
    if (image->isAlphaOnly()) {
        if (const auto* shader = as_SB(paint.getShader())) {
            auto shaderFP = GrFragmentProcessors::Make(
                    shader,
                    GrFPArgs(sdc, &sdc->colorInfo(), sdc->surfaceProps(), GrFPArgs::Scope::kDefault),
                    localToDevice);
            if (!shaderFP) {
                return;
            }
            fp = GrBlendFragmentProcessor::Make<SkBlendMode::kDstIn>(
                    std::move(fp), std::move(shaderFP));
        } else {
            fp = GrFragmentProcessor::MulInputByChildAlpha(std::move(fp));
        }
    }

    GrPaint grPaint;
    if (!SkPaintToGrPaintReplaceShader(sdc, paint, localToDevice, std::move(fp), &grPaint)) {
        return;
    }

    if (!mf) {
        if (dstClip) {
            SkPoint srcClipPoints[4];
            SkPoint* srcClip = nullptr;
            if (canUseTextureCoordsAsLocalCoords) {
                GrMapRectPoints(dst, src, dstClip, srcClipPoints, 4);
                srcClip = srcClipPoints;
            }
            sdc->fillQuadWithEdgeAA(
                    clip, std::move(grPaint), aaFlags, localToDevice, dstClip, srcClip);
        } else {
            sdc->fillRectWithEdgeAA(clip, std::move(grPaint), aaFlags, localToDevice, dst,
                                    canUseTextureCoordsAsLocalCoords ? &src : nullptr);
        }
    } else {
        GrStyledShape shape = dstClip ? GrStyledShape(SkPath::Polygon({dstClip, 4}, true))
                                      : GrStyledShape(dst);
        GrBlurUtils::DrawShapeWithMaskFilter(
                rContext, sdc, clip, shape, std::move(grPaint), localToDevice, mf);
    }
}

void Device::drawSpecial(SkSpecialImage* special,
                         const SkMatrix& localToDevice,
                         const SkSamplingOptions& origSampling,
                         const SkPaint& paint,
                         SkCanvas::SrcRectConstraint constraint) {
    SkASSERT(!paint.getMaskFilter() && !paint.getImageFilter());
    SkASSERT(special->isGaneshBacked());

    SkRect src = SkRect::Make(special->subset());
    SkRect dst = SkRect::MakeWH(special->width(), special->height());
    SkMatrix srcToDst = SkMatrix::RectToRectOrIdentity(src, dst);
    const SkSamplingOptions safeSampling = special->ganeshSafeSampling(origSampling);

    GrAA aa = fSurfaceDrawContext->chooseAA(paint);
    SkCanvas::QuadAAFlags aaFlags =
            (aa == GrAA::kYes) ? SkCanvas::kAll_QuadAAFlags : SkCanvas::kNone_QuadAAFlags;

    GrSurfaceProxyView view = SkSpecialImages::AsView(this->recordingContext(), special);
    if (!view) {
        SkASSERT(false);
        return;
    }
    if (constraint == SkCanvas::kFast_SrcRectConstraint) {
        view.proxy()->priv().exactify();
    }

    SkImage_Ganesh image(
            sk_ref_sp(special->getContext()), special->uniqueID(), std::move(view),
            special->colorInfo());
    this->drawEdgeAAImage(&image, src, dst, nullptr, aaFlags, localToDevice, safeSampling, paint,
                          constraint, srcToDst, SkTileMode::kClamp);
}

void Device::drawCoverageMask(const SkSpecialImage* mask,
                              const SkMatrix& maskToDevice,
                              const SkSamplingOptions& sampling,
                              const SkPaint& paint) {
    SkMatrix localToDevice = this->localToDevice();
    float ltd9[9], mtd9[9], tms9[9], mtl9[9];
    localToDevice.get9(ltd9);
    maskToDevice.get9(mtd9);
    if (!skia_rs_ganesh_surface_coverage_mask_matrices(
                ltd9, mtd9, mask->subset().fLeft, mask->subset().fTop, tms9, mtl9)) {
        return;
    }

    GrSurfaceProxyView view = SkSpecialImages::AsView(this->recordingContext(), mask);
    if (!view) {
        SkASSERT(false);
        return;
    }

    SkMatrix textureMaskSpace, maskToLocal;
    textureMaskSpace.set9(tms9);
    maskToLocal.set9(mtl9);

    std::pair tileModes{SkTileMode::kDecal, SkTileMode::kDecal};
    SkRect maskSubset = SkRect::Make(mask->subset());
    std::unique_ptr<GrFragmentProcessor> coverageFP = skgpu::ganesh::MakeFragmentProcessorFromView(
            this->recordingContext(), std::move(view), mask->alphaType(), sampling, tileModes,
            textureMaskSpace, &maskSubset, &maskSubset);
    coverageFP = GrFragmentProcessor::SwizzleOutput(std::move(coverageFP), skgpu::Swizzle("aaaa"));

    SurfaceDrawContext* sdc = fSurfaceDrawContext.get();
    GrPaint grPaint;
    SkPaintToGrPaint(sdc, paint, localToDevice, &grPaint);
    grPaint.setCoverageFragmentProcessor(std::move(coverageFP));

    GrAA aa = fSurfaceDrawContext->chooseAA(paint);
    SkCanvas::QuadAAFlags aaFlags =
            (aa == GrAA::kYes) ? SkCanvas::kAll_QuadAAFlags : SkCanvas::kNone_QuadAAFlags;

    SkRect maskRect = SkRect::MakeWH(mask->width(), mask->height());
    SkPoint local[4];
    maskToLocal.mapRectToQuad(local, maskRect);

    sdc->fillQuadWithEdgeAA(
            this->clip(), std::move(grPaint), SkToGrQuadAAFlags(aaFlags), localToDevice, local,
            nullptr);
}

void Device::drawImageQuadDirect(const SkImage* image,
                                 const SkRect& srcRect,
                                 const SkRect& dstRect,
                                 const SkPoint dstClip[4],
                                 SkCanvas::QuadAAFlags aaFlags,
                                 const SkMatrix* preViewMatrix,
                                 const SkSamplingOptions& origSampling,
                                 const SkPaint& paint,
                                 SkCanvas::SrcRectConstraint constraint) {
    SkRect src, dst;
    SkMatrix srcToDst;
    auto mode = TiledTextureUtils::OptimizeSampleArea(
            SkISize::Make(image->width(), image->height()), srcRect, dstRect, dstClip, &src, &dst,
            &srcToDst);
    if (mode == TiledTextureUtils::ImageDrawMode::kSkip) {
        return;
    }
    if (src.contains(image->bounds())) {
        constraint = SkCanvas::kFast_SrcRectConstraint;
    }
    SkTileMode tileMode = mode == TiledTextureUtils::ImageDrawMode::kDecal ? SkTileMode::kDecal
                                                                           : SkTileMode::kClamp;
    SkMatrix ctm = this->localToDevice();
    if (preViewMatrix) {
        ctm.preConcat(*preViewMatrix);
    }

    SkSamplingOptions sampling = origSampling;
    bool sharpenMM = fContext->priv().options().fSharpenMipmappedTextures;
    if (sampling.mipmap != SkMipmapMode::kNone &&
        TiledTextureUtils::CanDisableMipmap(ctm, srcToDst, sharpenMM)) {
        sampling = SkSamplingOptions(sampling.filter);
    }

    this->drawEdgeAAImage(image, src, dst, dstClip, aaFlags, ctm, sampling, paint, constraint,
                          srcToDst, tileMode);
}

void Device::drawEdgeAAImageSet(const SkCanvas::ImageSetEntry set[],
                                int count,
                                const SkPoint dstClips[],
                                const SkMatrix preViewMatrices[],
                                const SkSamplingOptions& sampling,
                                const SkPaint& paint,
                                SkCanvas::SrcRectConstraint constraint) {
    SkASSERT(count > 0);
    if (!can_use_draw_texture(paint, sampling)) {
        int dstClipIndex = 0;
        for (int i = 0; i < count; ++i) {
            SkASSERT(!set[i].fHasClip || dstClips);
            SkASSERT(set[i].fMatrixIndex < 0 || preViewMatrices);

            SkTCopyOnFirstWrite<SkPaint> entryPaint(paint);
            if (set[i].fAlpha != 1.f) {
                auto paintAlpha = paint.getAlphaf();
                entryPaint.writable()->setAlphaf(paintAlpha * set[i].fAlpha);
            }
            this->drawImageQuadDirect(
                    set[i].fImage.get(), set[i].fSrcRect, set[i].fDstRect,
                    set[i].fHasClip ? dstClips + dstClipIndex : nullptr,
                    static_cast<SkCanvas::QuadAAFlags>(set[i].fAAFlags),
                    set[i].fMatrixIndex < 0 ? nullptr : preViewMatrices + set[i].fMatrixIndex,
                    sampling, *entryPaint, constraint);
            dstClipIndex += 4 * set[i].fHasClip;
        }
        return;
    }

    GrSamplerState::Filter filter = sampling.filter == SkFilterMode::kNearest
                                            ? GrSamplerState::Filter::kNearest
                                            : GrSamplerState::Filter::kLinear;
    SkBlendMode mode = paint.getBlendMode_or(SkBlendMode::kSrcOver);

    AutoTArray<GrTextureSetEntry> textures(count);
    int base = 0, n = 0, p = 0;
    auto draw = [&](int nextBase, bool setMayHavePersp) {
        if (n > 0) {
            auto textureXform = GrColorSpaceXform::Make(set[base].fImage->imageInfo().colorInfo(),
                                                        fSurfaceDrawContext->colorInfo());
            fSurfaceDrawContext->drawTextureSet(this->clip(), textures.get() + base, n, p, filter,
                                                GrSamplerState::MipmapMode::kNone, mode, constraint,
                                                this->localToDevice(), std::move(textureXform),
                                                setMayHavePersp);
        }
        base = nextBase;
        n = 0;
        p = 0;
    };
    bool setMayHavePersp = this->localToDevice().hasPerspective();
    int dstClipIndex = 0;
    for (int i = 0; i < count; ++i) {
        SkASSERT(!set[i].fHasClip || dstClips);
        SkASSERT(set[i].fMatrixIndex < 0 || preViewMatrices);

        const SkPoint* clip = set[i].fHasClip ? dstClips + dstClipIndex : nullptr;
        dstClipIndex += 4 * set[i].fHasClip;

        if (!set[i].fSrcRect.isSorted()) {
            draw(i + 1, setMayHavePersp);
            continue;
        }

        GrSurfaceProxyView view;
        const SkImage_Base* image = as_IB(set[i].fImage.get());
        if (!image->isYUVA()) {
            std::tie(view, std::ignore) = skgpu::ganesh::AsView(
                    this->recordingContext(), image, skgpu::Mipmapped::kNo, this->targetProxy());
            if (image->isAlphaOnly()) {
                skgpu::Swizzle swizzle =
                        skgpu::Swizzle::Concat(view.swizzle(), skgpu::Swizzle("aaaa"));
                view = {view.detachProxy(), view.origin(), swizzle};
            }
        }

        if (!view) {
            draw(i + 1, setMayHavePersp);
            SkTCopyOnFirstWrite<SkPaint> entryPaint(paint);
            if (set[i].fAlpha != 1.f) {
                auto paintAlpha = paint.getAlphaf();
                entryPaint.writable()->setAlphaf(paintAlpha * set[i].fAlpha);
            }
            this->drawImageQuadDirect(
                    image, set[i].fSrcRect, set[i].fDstRect, clip,
                    static_cast<SkCanvas::QuadAAFlags>(set[i].fAAFlags),
                    set[i].fMatrixIndex < 0 ? nullptr : preViewMatrices + set[i].fMatrixIndex,
                    sampling, *entryPaint, constraint);
            continue;
        }

        textures[i].fProxyView = std::move(view);
        textures[i].fSrcAlphaType = image->alphaType();
        textures[i].fSrcRect = set[i].fSrcRect;
        textures[i].fDstRect = set[i].fDstRect;
        textures[i].fDstClipQuad = clip;
        textures[i].fPreViewMatrix =
                set[i].fMatrixIndex < 0 ? nullptr : preViewMatrices + set[i].fMatrixIndex;
        if (textures[i].fPreViewMatrix && textures[i].fPreViewMatrix->hasPerspective()) {
            setMayHavePersp = true;
        }
        textures[i].fColor = texture_color(paint.getColor4f(), set[i].fAlpha,
                                           SkColorTypeToGrColorType(image->colorType()),
                                           fSurfaceDrawContext->colorInfo());
        textures[i].fAAFlags = SkToGrQuadAAFlags(set[i].fAAFlags);

        if (n > 0 &&
            (!GrTextureProxy::ProxiesAreCompatibleAsDynamicState(
                     textures[i].fProxyView.proxy(), textures[base].fProxyView.proxy()) ||
             textures[i].fProxyView.swizzle() != textures[base].fProxyView.swizzle() ||
             set[i].fImage->alphaType() != set[base].fImage->alphaType() ||
             !SkColorSpace::Equals(set[i].fImage->colorSpace(), set[base].fImage->colorSpace()))) {
            draw(i, setMayHavePersp);
        }
        ++n;
        if (n == 1 || textures[i - 1].fProxyView.proxy() != textures[i].fProxyView.proxy()) {
            ++p;
        }
    }
    draw(count, setMayHavePersp);
}

bool Device::drawBlurredRRect(const SkRRect& rrect,
                              const SkPaint& paint,
                              SkV2,
                              float deviceSigma) {
    SkMatrix localToDevice = this->localToDevice();
    if (!localToDevice.isSimilarity()) {
        return false;
    }

    SurfaceDrawContext* sdc = fSurfaceDrawContext.get();
    const GrClip* clip = this->clip();
    GrRecordingContext* context = this->recordingContext();

    SkPaint skPaint = paint;
    skPaint.setMaskFilter(nullptr);
    GrPaint grPaint;
    SkPaintToGrPaint(sdc, skPaint, localToDevice, &grPaint);

    if (skgpu::BlurIsEffectivelyIdentity(deviceSigma)) {
        sdc->drawShape(clip, std::move(grPaint), GrAA::kYes, localToDevice, GrStyledShape(rrect));
        return true;
    }

    std::unique_ptr<GrFragmentProcessor> fp;
    auto devRRect = rrect.transform(localToDevice);
    bool devRRectIsRect = devRRect.has_value() && (*devRRect).isRect();
    bool devRRectIsCircle = devRRect.has_value() && SkRRectPriv::IsCircle(*devRRect);
    bool canBeRect = (rrect.isRect() && localToDevice.preservesRightAngles()) || devRRectIsRect;
    bool canBeCircle =
            (SkRRectPriv::IsCircle(rrect) && localToDevice.isSimilarity()) || devRRectIsCircle;

    if (canBeRect || canBeCircle) {
        if (canBeRect) {
            fp = GrBlurUtils::MakeRectBlur(
                    context, *context->priv().caps()->shaderCaps(), rrect.rect(),
                    devRRectIsRect ? std::optional((*devRRect).rect()) : std::nullopt,
                    localToDevice, deviceSigma);
        } else {
            SkRect devBounds;
            if (devRRectIsCircle) {
                devBounds = devRRect->getBounds();
            } else {
                SkPoint center = localToDevice.mapPoint(rrect.getBounds().center());
                SkScalar radius = localToDevice.mapVector(0, rrect.width() / 2.f).length();
                devBounds = {center.x() - radius, center.y() - radius,
                             center.x() + radius, center.y() + radius};
            }
            fp = GrBlurUtils::MakeCircleBlur(context, devBounds, deviceSigma);
        }
        if (!fp) {
            return false;
        }

        SkScalar scaleX, scaleY;
        if (localToDevice.isScaleTranslate()) {
            scaleX = localToDevice.getScaleX();
            scaleY = localToDevice.getScaleY();
        } else {
            SkSize scale;
            if (!localToDevice.decomposeScale(&scale, nullptr)) {
                return false;
            }
            scaleX = scale.width();
            scaleY = scale.height();
        }
        SkScalar outsetX = 0.0f, outsetY = 0.0f;
        skia_rs_ganesh_surface_direct_blur_src_outset(deviceSigma, scaleX, scaleY, &outsetX, &outsetY);
        SkRect srcProxyRect = rrect.rect().makeOutset(outsetX, outsetY);
        grPaint.setCoverageFragmentProcessor(std::move(fp));
        sdc->drawRect(clip, std::move(grPaint), GrAA::kNo, localToDevice, srcProxyRect);
        return true;
    }
    if (!localToDevice.rectStaysRect()) {
        return false;
    }
    if (!devRRect.has_value() || !SkRRectPriv::AllCornersCircular(*devRRect)) {
        return false;
    }

    auto deviceToLocal = localToDevice.invert();
    if (!deviceToLocal) {
        return false;
    }
    float localSigma = deviceToLocal->mapRadius(deviceSigma);

    fp = GrBlurUtils::MakeRRectBlur(context, localSigma, deviceSigma, rrect, *devRRect);
    if (!fp) {
        return false;
    }
    SkRect srcProxyRect = rrect.rect();
    srcProxyRect.outset(3.0f * localSigma, 3.0f * localSigma);
    grPaint.setCoverageFragmentProcessor(std::move(fp));
    sdc->drawRect(clip, std::move(grPaint), GrAA::kNo, localToDevice, srcProxyRect);
    return true;
}

// ============================================================================
// GrCanvas
// ============================================================================

SurfaceDrawContext* TopDeviceSurfaceDrawContext(const SkCanvas* canvas) {
    if (auto gpuDevice = SkCanvasPriv::TopDevice(canvas)->asGaneshDevice()) {
        return gpuDevice->surfaceDrawContext();
    }
    return nullptr;
}

SurfaceFillContext* TopDeviceSurfaceFillContext(const SkCanvas* canvas) {
    if (auto gpuDevice = SkCanvasPriv::TopDevice(canvas)->asGaneshDevice()) {
        return gpuDevice->surfaceFillContext();
    }
    return nullptr;
}

GrRenderTargetProxy* TopDeviceTargetProxy(const SkCanvas* canvas) {
    if (auto gpuDevice = SkCanvasPriv::TopDevice(canvas)->asGaneshDevice()) {
        return gpuDevice->targetProxy();
    }
    return nullptr;
}

SkIRect TopLayerBounds(const SkCanvas* canvas) {
    return SkCanvasPriv::TopDevice(canvas)->getGlobalBounds();
}

GrBackendRenderTarget TopLayerBackendRenderTarget(const SkCanvas* canvas) {
    auto proxy = TopDeviceTargetProxy(canvas);
    if (!proxy) {
        return {};
    }
    const GrRenderTarget* renderTarget = proxy->peekRenderTarget();
    return renderTarget ? renderTarget->getBackendRenderTarget() : GrBackendRenderTarget();
}

}  // namespace skgpu::ganesh
