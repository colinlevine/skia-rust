/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.24 (`skia-rs-graphite-device`),
// covering: src/gpu/graphite/Device.cpp

#include "src/gpu/graphite/Device.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkArc.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRegion.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkVertices.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/GraphiteTypes.h"
#include "include/gpu/graphite/Image.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/gpu/graphite/Surface.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTo.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkImageFilterTypes.h"  // IWYU pragma: keep
#include "src/core/SkLatticeIter.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkPaintPriv.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkSpecialImage.h"
#include "src/core/SkStrikeCache.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkVerticesPriv.h"
#include "src/core/SkVx.h"
#include "src/gpu/BlurUtils.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/TiledTextureUtils.h"
#include "src/gpu/graphite/AtlasProvider.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextOptionsPriv.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/DrawAtlas.h"
#include "src/gpu/graphite/DrawTypes.h"
#include "src/gpu/graphite/Image_Base_Graphite.h"
#include "src/gpu/graphite/Image_Graphite.h"
#include "src/gpu/graphite/KeyContext.h"
#include "src/gpu/graphite/PaintParams.h"
#include "src/gpu/graphite/PathAtlas.h"
#include "src/gpu/graphite/RasterPathAtlas.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/SpecialImage_Graphite.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureProxyView.h"
#include "src/gpu/graphite/TextureUtils.h"
#include "src/gpu/graphite/draw/DrawContext.h"
#include "src/gpu/graphite/draw/DrawList.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/geom/AnalyticBlurMask.h"
#include "src/gpu/graphite/geom/AnalyticRRectBlurMask.h"
#include "src/gpu/graphite/geom/BoundsManager.h"
#include "src/gpu/graphite/geom/CoverageMaskShape.h"
#include "src/gpu/graphite/geom/EdgeAAQuad.h"
#include "src/gpu/graphite/geom/Geometry.h"
#include "src/gpu/graphite/geom/IntersectionTree.h"
#include "src/gpu/graphite/geom/NonMSAAClip.h"
#include "src/gpu/graphite/geom/Shape.h"
#include "src/gpu/graphite/geom/SubRunData.h"
#include "src/gpu/graphite/geom/Transform.h"
#include "src/gpu/graphite/task/Task.h"
#include "src/gpu/graphite/task/UploadTask.h"
#include "src/gpu/graphite/text/GlyphData.h"
#include "src/image/SkImage_Base.h"
#include "src/rust_bridge/gen/skia_rs_graphite_device.h"
#include "src/text/gpu/SlugImpl.h"
#include "src/text/gpu/SubRunContainer.h"
#include "src/text/gpu/TextBlobRedrawCoordinator.h"
#include "src/text/gpu/VertexFiller.h"

#if defined(SK_ENABLE_SPARSE_STRIPS)
#include "src/gpu/graphite/GlobalCache.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/gpu/graphite/geom/EndCaps.h"
#include "src/gpu/graphite/geom/WideTiles.h"
#include "src/gpu/graphite/sparse_strips/SparseStripsConfig.h"
#include "src/gpu/graphite/sparse_strips/StripGenerator.h"
#endif

#include <algorithm>
#include <atomic>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <optional>
#include <string>
#include <tuple>
#include <unordered_map>
#include <vector>

#if defined(GPU_TEST_UTILS)
int gOverrideMaxTextureSizeGraphite = 0;
std::atomic<int> gNumTilesDrawnGraphite{0};
#endif

namespace {

#ifndef SKIA_RS_U_FfiGraphiteRect_anonymous_to_rs_grect_const_skgp_e5f580
#define SKIA_RS_U_FfiGraphiteRect_anonymous_to_rs_grect_const_skgp_e5f580
inline FfiGraphiteRect to_rs_grect(const skgpu::graphite::Rect& r) {
    FfiGraphiteRect out;
    r.vals().store(out.vals);
    return out;
}
#endif
#ifndef SKIA_RS_U_skgpu_graphite_Rect_anonymous_from_rs_grect_FfiG_de80cf
#define SKIA_RS_U_skgpu_graphite_Rect_anonymous_from_rs_grect_FfiG_de80cf
inline skgpu::graphite::Rect from_rs_grect(FfiGraphiteRect r) {
    return skgpu::graphite::Rect::FromVals(skvx::float4::Load(r.vals));
}
#endif
#ifndef SKIA_RS_U_FfiRect_anonymous_to_rs_rect_SkRect_39c7dd
#define SKIA_RS_U_FfiRect_anonymous_to_rs_rect_SkRect_39c7dd
inline FfiRect to_rs_rect(SkRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_from_rs_rect_FfiRect_7f61ec
#define SKIA_RS_U_SkRect_anonymous_from_rs_rect_FfiRect_7f61ec
inline SkRect from_rs_rect(FfiRect r) { return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#endif

#ifndef SKIA_RS_U_FfiTransform_anonymous_to_rs_transform_const_skg_9bde7a
#define SKIA_RS_U_FfiTransform_anonymous_to_rs_transform_const_skg_9bde7a
inline FfiTransform to_rs_transform(const skgpu::graphite::Transform& t) {
    FfiTransform out;
    t.matrix().getColMajor(out.m);
    t.inverse().getColMajor(out.inv_m);
    out.typ = static_cast<uint32_t>(t.type());
    auto sf = (t.type() < skgpu::graphite::Transform::Type::kPerspective)
            ? t.scaleFactors({0.f, 0.f}) : std::pair<float, float>{1.f, 1.f};
    out.min_scale_factor = sf.first;
    out.max_scale_factor = sf.second;
    return out;
}
#endif

#ifndef SKIA_RS_U_std_string_anonymous_rust_chained_label_std_stri_bfafaa
#define SKIA_RS_U_std_string_anonymous_rust_chained_label_std_stri_bfafaa
std::string rust_chained_label(std::string_view base, const char* forEmpty, const char* forConcat) {
    char buf[256];
    auto* ptr = reinterpret_cast<const uint8_t*>(base.data());
    size_t len = skia_rs_graphite_device_chained_label(
            ptr, base.size(), forEmpty, forConcat, reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    if (len <= sizeof(buf)) return std::string(buf, len);
    std::string out(len, '\0');
    skia_rs_graphite_device_chained_label(
            ptr, base.size(), forEmpty, forConcat, reinterpret_cast<uint8_t*>(out.data()), out.size());
    return out;
}
#endif

}  // namespace

namespace skgpu::graphite {

class Recording;
enum class TextureFormat : uint8_t;

#undef ASSERT_SINGLE_OWNER
#define ASSERT_SINGLE_OWNER SkASSERT(fRecorder); SKGPU_ASSERT_SINGLE_OWNER(fRecorder->singleOwner())

namespace {

const SkStrokeRec& DefaultFillStyle() {
    static const SkStrokeRec kFill(SkStrokeRec::kFill_InitStyle);
    return kFill;
}

std::optional<SkColor4f> extract_paint_color(const PaintParams& p, const SkColorInfo& dst) {
    if (p.shader() || p.imageShader() || p.colorFilter()) return std::nullopt;
    return PaintParams::Color4fPrepForDst(p.color(), dst);
}

Rect snap_rect_to_pixels(const Transform& l2d, const Rect& rect, float* strokeW = nullptr) {
    FfiTransform t = to_rs_transform(l2d);
    auto res = skia_rs_graphite_device_snap_rect_to_pixels(
            &t, to_rs_grect(rect), strokeW != nullptr, strokeW ? *strokeW : 0.f);
    if (strokeW) *strokeW = res.stroke_width;
    return from_rs_grect(res.rect);
}

Rect snap_rect_and_style(const Transform& l2d, const Rect& rect, SkStrokeRec& style) {
    if (style.isFillStyle()) return snap_rect_to_pixels(l2d, rect);
    const bool sAndF = style.getStyle() == SkStrokeRec::kStrokeAndFill_Style;
    float w = style.getWidth();
    Rect snapped = snap_rect_to_pixels(l2d, rect, &w);
    style.setStrokeStyle(w, sAndF);
    return snapped;
}

void snap_src_and_dst_rect_to_pixels(const Transform& l2d, SkRect* src, SkRect* dst) {
    FfiTransform t = to_rs_transform(l2d);
    auto res = skia_rs_graphite_device_snap_src_and_dst_rect_to_pixels(
            &t, to_rs_rect(*src), to_rs_rect(*dst));
    *src = from_rs_rect(res.src_rect);
    *dst = from_rs_rect(res.dst_rect);
}

Rect get_inner_bounds(const Geometry& g, const Transform& l2d) {
    auto inset = [&](Rect r) {
        FfiTransform t = to_rs_transform(l2d);
        return from_rs_grect(skia_rs_graphite_device_compute_inner_fill_bounds(to_rs_grect(r), &t));
    };
    if (g.isEdgeAAQuad() && g.edgeAAQuad().isRect()) return inset(g.edgeAAQuad().bounds());
    if (g.isShape()) {
        if (g.shape().isRect())  return inset(g.shape().rect());
        if (g.shape().isRRect()) return inset(SkRRectPriv::InnerBounds(g.shape().rrect()));
    }
    return Rect::InfiniteInverted();
}

inline SkIRect rect_to_pixelbounds(const Rect& r) { return r.makeRoundOut().asSkIRect(); }

bool is_simple_shape(const Shape& s, const Transform& l2d, SkStrokeRec::Style style) {
    bool allCirc = false;
    if (s.isRRect() && style == SkStrokeRec::kStroke_Style) {
        allCirc = SkRRectPriv::AllCornersRelativelyCircular(
                s.rrect(), l2d.localAARadius(s.bounds()) * Shape::kDefaultPixelTolerance);
    }
    return skia_rs_graphite_device_is_simple_shape(
            s.isFloodFill(), s.inverted(), s.isRect(), s.isRRect(), s.isLine(),
            allCirc, static_cast<int32_t>(style));
}

const Renderer* map_msaa_choice(const RendererProvider* r, const Shape& s, uint8_t choice) {
    switch (choice) {
        case 15: return r->tessellatedStrokes(s.inverted());
        case 16: return r->convexTessellatedWedges();
        case 17: return r->stencilTessellatedWedges(s.fillType());
        case 18: return r->strokeAndFillTessellatedWedges(s.fillType());
        case 19: return r->stencilTessellatedCurvesAndTris(s.fillType());
        case 20: return r->strokeAndFillTessellatedCurvesAndTris(s.fillType());
        default: return nullptr;
    }
}

class ScopedDrawBuilder {
public:
    SK_ONLY_STACK_ALLOCATABLE;
    explicit ScopedDrawBuilder(Recorder* r)
            : fRecorder(r), fKDB(r->priv().popOrCreateKeyAndDataBuilder()) {
        SkDEBUGCODE(gatherer()->checkReset(); builder()->checkReset();)
    }
    ~ScopedDrawBuilder() {
        gatherer()->resetForDraw();
        builder()->resetForDraw();
        fRecorder->priv().pushKeyAndDataBuilder(std::move(fKDB));
    }
    PipelineDataGatherer* gatherer() { return &fKDB->first; }
    PaintParamsKeyBuilder* builder() { return &fKDB->second; }
    ScopedDrawBuilder(const ScopedDrawBuilder&) = delete;
    ScopedDrawBuilder& operator=(const ScopedDrawBuilder&) = delete;
private:
    Recorder* fRecorder;
    std::unique_ptr<KeyAndDataBuilder> fKDB;
};

}  // namespace

class Device::IntersectionTreeSet {
public:
    IntersectionTreeSet() : fHandle(skia_rs_graphite_device_intersection_tree_set_new()) {}
    ~IntersectionTreeSet() { skia_rs_graphite_device_intersection_tree_set_free(fHandle); }
    DisjointStencilIndex add(CompressedPaintersOrder order, Rect rect) {
        uint16_t bits = skia_rs_graphite_device_intersection_tree_set_add(
                fHandle, order.bits(), to_rs_grect(rect));
        static_assert(sizeof(DisjointStencilIndex) == sizeof(uint16_t));
        auto stencil = std::bit_cast<DisjointStencilIndex>(bits);
        SkASSERT(stencil != DrawOrder::kUnassigned);
        return stencil;
    }
    void reset() { skia_rs_graphite_device_intersection_tree_set_reset(fHandle); }
private:
    SafeIntersectionTreeSet* fHandle;
};

sk_sp<Device> Device::Make(Recorder* r, const SkImageInfo& ii, Budgeted budgeted,
                           Mipmapped mm, SkBackingFit fit, const SkSurfaceProps& props,
                           LoadOp initOp, std::string_view label,
                           bool registerWithRecorder, bool allowUnpremul) {
    SkASSERT(!(mm == Mipmapped::kYes && fit == SkBackingFit::kApprox));
    if (!r) return nullptr;
    const Caps* caps = r->priv().caps();
    SkISize dims = (fit == SkBackingFit::kApprox) ? GetApproxSize(ii.dimensions()) : ii.dimensions();
    auto ti = caps->getDefaultSampledTextureInfo(
            ii.colorType(), mm, r->priv().isProtected(), Renderable::kYes);
    return Make(r, TextureProxy::Make(caps, r->priv().resourceProvider(), dims, ti, budgeted, label),
                ii.dimensions(), ii.colorInfo(), props, initOp, registerWithRecorder, allowUnpremul);
}

sk_sp<Device> Device::Make(Recorder* r, sk_sp<TextureProxy> target, SkISize devSize,
                           const SkColorInfo& ci, const SkSurfaceProps& props, LoadOp initOp,
                           bool registerWithRecorder, bool allowUnpremul) {
    if (!r || !target) return nullptr;
    const Caps* caps = r->priv().caps();
    if (skia_rs_graphite_device_strategy_requires_msaa_target(
                static_cast<uint8_t>(r->priv().rendererProvider()->pathRendererStrategy())) &&
        caps->getCompatibleMSAASampleCount(target->textureInfo()) <= SampleCount::k1) {
        return nullptr;
    }
    auto dc = DrawContext::Make(caps, std::move(target), devSize, ci, props, allowUnpremul);
    if (!dc) return nullptr;
    if (initOp == LoadOp::kClear)        dc->clear(SkColors::kTransparent);
    else if (initOp == LoadOp::kDiscard) dc->discard();

    sk_sp<Device> dev{new Device(r, std::move(dc))};
    if (registerWithRecorder) {
        r->registerDevice(dev);
    } else {
        SkDEBUGCODE(dev->fScopedRecordingID = r->priv().nextRecordingID();)
    }
    return dev;
}

Device::Device(Recorder* r, sk_sp<DrawContext> dc)
        : SkDevice(dc->imageInfo(), dc->surfaceProps())
        , fRecorder(r), fDC(std::move(dc)), fClip(this)
        , fColorDepthBoundsManager(std::make_unique<HybridBoundsManager>(
                  fDC->imageInfo().dimensions(), 16, 64, 32))
        , fDisjointStencilSet(std::make_unique<IntersectionTreeSet>())
        , fCachedLocalToDevice(SkM44())
        , fCurrentDepth(DrawOrder::kClearDepth)
        , fSubRunControl(r->priv().caps()->getSubRunControl(
                  fDC->surfaceProps().isUseDeviceIndependentFonts())) {
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (r->priv().rendererProvider()->pathRendererStrategy() ==
        PathRendererStrategy::kCPUSparseStripsMSAA8) {
        fStripGenerator = std::make_unique<StripGenerator>(
                this->width(), this->height(),
                r->priv().sharedContext()->globalCache()->getLUTArray(), r);
    }
#endif
}

Device::~Device() {
    SkASSERT(!fRecorder || fScopedRecordingID != 0);
}

#if defined(GPU_TEST_UTILS)
int Device::testingOnly_pendingRenderSteps() const { return fDC->pendingRenderSteps(); }
#endif

void Device::setImmutable() {
    if (!fRecorder) return;
    this->flushPendingWork(nullptr);
    fRecorder->deregisterDevice(this);
    this->abandonRecorder();
    this->resetStorageCache();
}

bool Device::notifyInUse(Recorder* r, DrawContext* dc) {
    if (this->isScratchDevice()) {
        if (fLastTask) {
            if (dc) dc->stageScratchReadDependency(fDC->target().refProxy(), fLastTask);
            else { r->priv().addPendingRead(fDC->target().proxy()); r->priv().add(fLastTask); }
        }
        return false;
    }
    if (fRecorder == r) {
        this->flushPendingWork(nullptr);
        if (dc) fMustFlushDependencies = true;
    }
    return !fRecorder || this->unique();
}

bool Device::hasPendingReads(const TextureProxy* t) const { return fRecorder && fDC->readsTexture(t); }

const Transform& Device::localToDeviceTransform() {
    if (this->checkLocalToDeviceDirty()) fCachedLocalToDevice = Transform{this->localToDevice44()};
    return fCachedLocalToDevice;
}

SkStrikeDeviceInfo Device::strikeDeviceInfo() const {
    return {this->surfaceProps(), this->scalerContextFlags(), &fSubRunControl};
}

sk_sp<SkDevice> Device::createDevice(const CreateInfo& info, const SkPaint*) {
    return Make(fRecorder, info.fInfo, Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kApprox,
                this->surfaceProps().cloneWithPixelGeometry(info.fPixelGeometry),
                info.fInfo.isOpaque() ? LoadOp::kDiscard : LoadOp::kClear,
                rust_chained_label(fDC->target().proxy()->label(), "ChildDevice", "_ChildDevice"));
}

sk_sp<SkSurface> Device::makeSurface(const SkImageInfo& ii, const SkSurfaceProps& p) {
    return SkSurfaces::RenderTarget(fRecorder, ii, Mipmapped::kNo, &p);
}

sk_sp<Image> Device::makeImageCopy(const SkIRect& subset, Budgeted b, Mipmapped mm, SkBackingFit fit) {
    ASSERT_SINGLE_OWNER
    this->flushPendingWork(nullptr);
    return Image::Copy(fRecorder, nullptr, fDC->target(), this->imageInfo().colorInfo(),
                       subset, b, mm, fit,
                       rust_chained_label(fDC->target().proxy()->label(),
                                          "CopyDeviceTexture", "_DeviceCopy"));
}

bool Device::onReadPixels(const SkPixmap& pm, int srcX, int srcY) {
#if defined(GPU_TEST_UTILS)
    ASSERT_SINGLE_OWNER
    if (Context* ctx = fRecorder->priv().context()) {
        auto rec = fRecorder->snap();
        if (!rec || !ctx->insertRecording({rec.get()})) return false;
        return ctx->priv().readPixels(pm, fDC->target(), this->imageInfo(), srcX, srcY);
    }
#endif
    return false;
}

bool Device::onWritePixels(const SkPixmap& src, int x, int y) {
    ASSERT_SINGLE_OWNER
    const TextureProxy* target = fDC->target().proxy();
    if (!fRecorder->priv().caps()->isCopyableDst(target->textureInfo())) {
        auto img = SkImages::TextureFromImage(
                fRecorder, SkImages::RasterFromPixmap(src, nullptr, nullptr).get());
        if (!img) return false;
        SkPaint paint;
        paint.setBlendMode(SkBlendMode::kSrc);
        this->drawImageRect(img.get(), nullptr, SkRect::MakeXYWH(x, y, src.width(), src.height()),
                            SkFilterMode::kNearest, paint, SkCanvas::kFast_SrcRectConstraint);
        return true;
    }
    SkIRect dstRect = SkIRect::MakePtSize({x, y}, src.dimensions());
    if (!target->isFullyLazy() && !dstRect.intersect(SkIRect::MakeSize(target->dimensions()))) {
        return false;
    }
    MipLevel lvl{src.addr(dstRect.fLeft - x, dstRect.fTop - y), src.rowBytes()};
    this->internalFlush();
    return fDC->recordUpload(fRecorder, UploadSource::Make(
            fRecorder->priv().caps(), fDC->target(), src.info().colorInfo(),
            this->imageInfo().colorInfo(), SkSpan(&lvl, 1), dstRect));
}

bool Device::isClipAntiAliased() const {
    auto t = fClip.clipState();
    if (t == ClipStack::ClipState::kWideOpen || t == ClipStack::ClipState::kEmpty) return false;
    if (t == ClipStack::ClipState::kDeviceRect) {
        const Rect& r = (*fClip.begin()).fShape.rect();
        return r != r.makeRoundOut();
    }
    return true;
}

SkIRect Device::devClipBounds() const { return rect_to_pixelbounds(fClip.conservativeBounds()); }

void Device::android_utils_clipAsRgn(SkRegion* region) const {
    SkIRect bounds = this->devClipBounds();
    region->setRect(bounds);
    const SkRegion devBounds(bounds);
    for (const ClipStack::Element& e : fClip) {
        SkRegion tmp;
        if (e.fShape.isRect() && e.fLocalToDevice.type() == Transform::Type::kIdentity) {
            tmp.setRect(rect_to_pixelbounds(e.fShape.rect()));
        } else {
            tmp.setPath(e.fShape.asPath().makeTransform(e.fLocalToDevice), devBounds);
        }
        region->op(tmp, (SkRegion::Op)e.fOp);
    }
}

void Device::clipRect(const SkRect& r, SkClipOp op, bool aa) {
    fClip.clipShape(this->localToDeviceTransform(), Shape{r}, op,
                    aa ? ClipStack::PixelSnapping::kNo : ClipStack::PixelSnapping::kYes);
}
void Device::clipRRect(const SkRRect& rr, SkClipOp op, bool aa) {
    fClip.clipShape(this->localToDeviceTransform(), Shape{rr}, op,
                    aa ? ClipStack::PixelSnapping::kNo : ClipStack::PixelSnapping::kYes);
}
void Device::clipPath(const SkPath& p, SkClipOp op, bool) {
    fClip.clipShape(this->localToDeviceTransform(), Shape{p}, op);
}
void Device::onClipShader(sk_sp<SkShader> s) { fClip.clipShader(std::move(s)); }
void Device::clipRegion(const SkRegion& rgn, SkClipOp op) {
    Transform g2d{this->globalToDevice()};
    if (rgn.isEmpty())     fClip.clipShape(g2d, Shape{}, op);
    else if (rgn.isRect()) fClip.clipShape(g2d, Shape{SkRect::Make(rgn.getBounds())}, op,
                                           ClipStack::PixelSnapping::kYes);
    else                   fClip.clipShape(g2d, Shape{rgn.getBoundaryPath()}, op);
}
void Device::replaceClip(const SkIRect&) {}

void Device::drawPaint(const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    Shape inv;
    inv.setInverted(true);
    this->drawGeometry(this->localToDeviceTransform(), Geometry(inv), PaintParams(paint),
                       DefaultFillStyle());
}

void Device::drawRect(const SkRect& r, const SkPaint& paint) {
    Rect rect(r);
    SkStrokeRec style(paint);
    if (!paint.isAntiAlias()) rect = snap_rect_and_style(this->localToDeviceTransform(), rect, style);
    this->drawGeometryWithPathEffect(this->localToDeviceTransform(), Geometry(Shape(rect)),
                                     PaintParams(paint), style, paint.getPathEffect());
}

void Device::drawVertices(const SkVertices* v, sk_sp<SkBlender> b, const SkPaint& p, bool skipCS) {
    const SkBlender* pb = !v->priv().hasColors() ? nullptr
                        : b ? b.get() : GetBlendModeSingleton(SkBlendMode::kSrcOver);
    this->drawGeometry(this->localToDeviceTransform(), Geometry(sk_ref_sp(v)),
                       PaintParams(p, pb, skipCS), DefaultFillStyle());
}

bool Device::drawAsTiledImageRect(SkCanvas* canvas, const SkImage* img, const SkRect* src,
                                  const SkRect& dst, const SkSamplingOptions& sampling,
                                  const SkPaint& paint, SkCanvas::SrcRectConstraint constraint) {
    auto* r = canvas->recorder();
    if (!r) return false;
    size_t maxTex = r->priv().caps()->maxTextureSize();
#if defined(GPU_TEST_UTILS)
    if (gOverrideMaxTextureSizeGraphite) maxTex = gOverrideMaxTextureSizeGraphite;
    gNumTilesDrawnGraphite.store(0, std::memory_order_relaxed);
#endif
    SkRect fSrc = *src, fDst = dst;
    if (!paint.isAntiAlias()) snap_src_and_dst_rect_to_pixels(this->localToDeviceTransform(), &fSrc, &fDst);
    [[maybe_unused]] auto [wasTiled, nTiles] = skgpu::TiledTextureUtils::DrawAsTiledImageRect(
            canvas, img, fSrc, fDst, SkCanvas::kAll_QuadAAFlags, sampling, &paint, constraint,
            true, r->priv().getResourceCacheLimit(), maxTex);
#if defined(GPU_TEST_UTILS)
    gNumTilesDrawnGraphite.store(nTiles, std::memory_order_relaxed);
#endif
    return wasTiled;
}

void Device::drawMesh(const SkMesh& mesh, sk_sp<SkBlender> blender, const SkPaint& paint) {
    if (!mesh.isValid()) return;
    sk_sp<SkMesh::VertexBuffer> vb = mesh.refVertexBuffer();
    sk_sp<SkMesh::IndexBuffer> ib = mesh.refIndexBuffer();
    size_t vOff = mesh.vertexOffset(), iOff = mesh.indexOffset();
    if (auto* pVB = static_cast<SkMeshPriv::VB*>(vb.get()); pVB && pVB->peek()) {
        vb = SkMeshPriv::CpuVertexBuffer::Make(
                SkTAddOffset<const void>(pVB->peek(), vOff), mesh.vertexCount() * mesh.spec()->stride());
        vOff = 0;
    }
    if (ib) {
        if (auto* pIB = static_cast<SkMeshPriv::IB*>(ib.get()); pIB && pIB->peek()) {
            ib = SkMeshPriv::CpuIndexBuffer::Make(
                    SkTAddOffset<const void>(pIB->peek(), iOff), mesh.indexCount() * sizeof(uint16_t));
            iOff = 0;
        }
    }
    SkSpan<SkMesh::ChildPtr> ch(const_cast<SkMesh::ChildPtr*>(mesh.children().data()),
                                mesh.children().size());
    auto res = ib ? SkMesh::MakeIndexed(mesh.refSpec(), mesh.mode(), std::move(vb),
                                        mesh.vertexCount(), vOff, std::move(ib),
                                        mesh.indexCount(), iOff, mesh.refUniforms(), ch, mesh.bounds())
                  : SkMesh::Make(mesh.refSpec(), mesh.mode(), std::move(vb),
                                 mesh.vertexCount(), vOff, mesh.refUniforms(), ch, mesh.bounds());
    SkASSERT(res.mesh.isValid());
    SkBlender* pb = (blender && SkMeshSpecificationPriv::HasColors(*res.mesh.spec()))
            ? blender.get() : nullptr;
    this->drawGeometry(this->localToDeviceTransform(), Geometry(res.mesh),
                       PaintParams(paint, pb).makeWithMesh(mesh), DefaultFillStyle());
}

void Device::drawImageLattice(const SkImage* img, const SkCanvas::Lattice& lat,
                              const SkRect& dst, SkFilterMode filter, const SkPaint& paint) {
    SkLatticeIter iter(lat, dst);
    SkRect s, d; bool isFixed = false; SkColor col;
    while (iter.next(&s, &d, &isFixed, &col)) {
        if (isFixed) {
            this->drawGeometry(this->localToDeviceTransform(),
                               Geometry(EdgeAAQuad(d, EdgeAAQuad::Flags::kNone)),
                               PaintParams(paint, SkColor4f::FromColor(col)), DefaultFillStyle());
        } else {
            SkCanvas::ImageSetEntry e(sk_ref_sp(img), s, d, 1.f, SkCanvas::kNone_QuadAAFlags);
            this->drawEdgeAAImageSet(&e, 1, nullptr, nullptr, SkSamplingOptions(filter),
                                     paint, SkCanvas::kStrict_SrcRectConstraint);
        }
    }
}

void Device::drawAtlas(SkSpan<const SkRSXform> xform, SkSpan<const SkRect> tex,
                       SkSpan<const SkColor> colors, sk_sp<SkBlender> blender, const SkPaint& p) {
    if (xform.empty()) return;
    const SkBlender* pb = blender ? blender.get() : GetBlendModeSingleton(SkBlendMode::kSrcOver);
    PaintParams base(p);
    for (size_t i = 0; i < xform.size(); ++i) {
        SkMatrix m;
        m.setRSXform(xform[i]);
        m.preTranslate(-tex[i].left(), -tex[i].top());
        this->drawGeometry(Transform(SkM44(this->localToDevice() * m)),
                           Geometry(Shape(Rect(tex[i]))),
                           colors.empty() ? base
                                          : base.makeWithPrimitiveColor(pb, SkColor4f::FromColor(colors[i])),
                           DefaultFillStyle());
    }
}

void Device::drawOval(const SkRect& oval, const SkPaint& paint) {
    if (paint.getPathEffect()) {
        this->drawGeometryWithPathEffect(this->localToDeviceTransform(),
                                         Geometry(Shape(SkPath::Oval(oval))),
                                         PaintParams(paint), SkStrokeRec(paint), paint.getPathEffect());
    } else {
        this->drawRRect(SkRRect::MakeOval(oval), paint);
    }
}

void Device::drawArc(const SkArc& arc, const SkPaint& paint) {
    if (skia_rs_graphite_device_is_arc_oval_fast_path(
                paint.getPathEffect() != nullptr, arc.sweepAngle(),
                paint.getStyle() == SkPaint::kFill_Style, paint.getStyle() == SkPaint::kStroke_Style,
                static_cast<uint8_t>(paint.getStrokeCap()), arc.isWedge())) {
        this->drawRRect(SkRRect::MakeOval(arc.oval()), paint);
    } else {
        this->drawGeometryWithPathEffect(this->localToDeviceTransform(), Geometry(Shape(arc)),
                                         PaintParams(paint), SkStrokeRec(paint), paint.getPathEffect());
    }
}

void Device::drawRRect(const SkRRect& rr, const SkPaint& paint) {
    Shape s;
    SkStrokeRec style(paint);
    if (paint.isAntiAlias()) {
        s.setRRect(rr);
    } else {
        Rect snapped = snap_rect_and_style(this->localToDeviceTransform(), rr.rect(), style);
        SkRRect srr;
        srr.setRectRadii(snapped.asSkRect(), rr.radii().data());
        s.setRRect(srr);
    }
    this->drawGeometryWithPathEffect(this->localToDeviceTransform(), Geometry(s),
                                     PaintParams(paint), style, paint.getPathEffect());
}

void Device::drawDRRect(const SkRRect& outer, const SkRRect& inner, const SkPaint& paint) {
    if (paint.getPathEffect() || paint.getStyle() != SkPaint::kFill_Style) {
        this->SkDevice::drawDRRect(outer, inner, paint);
        return;
    }
    static_assert(sizeof(SkVector) == 2 * sizeof(float));
    float oRad[4][2], iRad[4][2];
    std::memcpy(oRad, outer.radii().data(), sizeof(oRad));
    std::memcpy(iRad, inner.radii().data(), sizeof(iRad));
    FfiTransform t = to_rs_transform(this->localToDeviceTransform());
    auto dec = skia_rs_graphite_device_analyze_drrect(
            to_rs_rect(outer.rect()), outer.isRect(), oRad,
            to_rs_rect(inner.rect()), inner.isRect(), iRad, &t);

    if (dec.kind == 0) { this->drawRect(from_rs_rect(dec.rect), paint); return; }
    if (dec.kind == 1 || dec.kind == 2) {
        SkPaint sp = paint;
        sp.setStroke(true);
        sp.setStrokeWidth(dec.stroke_width);
        sp.setStrokeCap(SkPaint::kButt_Cap);
        sp.setStrokeMiter(4.f);
        sp.setStrokeJoin(static_cast<SkPaint::Join>(dec.join));
        if (dec.kind == 1) {
            this->drawRect(from_rs_rect(dec.rect), sp);
        } else {
            SkVector corners[4];
            std::memcpy(corners, dec.radii, sizeof(corners));
            SkRRect srr;
            srr.setRectRadii(from_rs_rect(dec.rect), corners);
            this->drawRRect(srr, sp);
        }
        return;
    }
    fClip.save();
    fClip.clipShape(this->localToDeviceTransform(),
                    inner.isRect() ? Shape{inner.rect()} : Shape{inner}, SkClipOp::kDifference,
                    paint.isAntiAlias() ? ClipStack::PixelSnapping::kNo : ClipStack::PixelSnapping::kYes);
    if (outer.isRect()) this->drawRect(outer.rect(), paint);
    else                this->drawRRect(outer, paint);
    fClip.restore();
}

void Device::drawPath(const SkPath& path, const SkPaint& paint) {
    if (!paint.getPathEffect() && !path.isInverseFillType()) {
        SkPoint pts[2];
        if (path.isLine(pts)) {
            if (paint.getStyle() != SkPaint::kFill_Style) this->drawPoints(SkCanvas::kLines_PointMode, pts, paint);
            return;
        }
        if (SkRect oval; path.isOval(&oval))   { this->drawOval(oval, paint); return; }
        if (SkRRect rr; path.isRRect(&rr))     { this->drawRRect(rr, paint); return; }
        bool closed = false;
        if (SkRect r; path.isRect(&r, &closed) &&
            (paint.getStyle() == SkPaint::kFill_Style || closed)) {
            this->drawRect(r, paint);
            return;
        }
        SkRect rects[2]; SkPathDirection dirs[2];
        if (paint.getStyle() == SkPaint::kFill_Style && SkPathPriv::IsNestedFillRects(path, rects, dirs)) {
            if (path.getFillType() == SkPathFillType::kWinding && dirs[0] == dirs[1]) {
                this->drawRect(rects[0], paint);
            } else {
                this->drawDRRect(SkRRect::MakeRect(rects[0]), SkRRect::MakeRect(rects[1]), paint);
            }
            return;
        }
    }
    this->drawGeometryWithPathEffect(this->localToDeviceTransform(), Geometry(Shape(path)),
                                     PaintParams(paint), SkStrokeRec(paint), paint.getPathEffect());
}

void Device::drawPoints(SkCanvas::PointMode mode, SkSpan<const SkPoint> pts, const SkPaint& paint) {
    if (pts.empty()) return;
    size_t count = pts.size(), next = (mode == SkCanvas::kPoints_PointMode) ? 0 : 1;
    SkStrokeRec stroke(paint, SkPaint::kStroke_Style);
    if (mode == SkCanvas::kPoints_PointMode) {
        if (paint.getStrokeCap() == SkPaint::kButt_Cap) {
            stroke.setStrokeParams(SkPaint::kSquare_Cap, paint.getStrokeJoin(), paint.getStrokeMiter());
        }
    } else {
        --count;
    }
    const PaintParams pp(paint);
    size_t inc = (mode == SkCanvas::kLines_PointMode) ? 2 : 1;
    for (size_t i = 0; i < count; i += inc) {
        this->drawGeometryWithPathEffect(this->localToDeviceTransform(),
                                         Geometry(Shape(pts[i], pts[i + next])),
                                         pp, stroke, paint.getPathEffect());
    }
}

void Device::drawEdgeAAQuad(const SkRect& rect, const SkPoint clip[4],
                            SkCanvas::QuadAAFlags aaFlags, const SkColor4f& color, SkBlendMode mode) {
    auto flags = static_cast<EdgeAAQuad::Flags>(aaFlags);
    this->drawGeometry(this->localToDeviceTransform(),
                       Geometry(clip ? EdgeAAQuad(clip, flags) : EdgeAAQuad(rect, flags)),
                       PaintParams(color, mode), DefaultFillStyle());
}

void Device::drawEdgeAAImageSet(const SkCanvas::ImageSetEntry set[], int count,
                                const SkPoint dstClips[], const SkMatrix preViewMatrices[],
                                const SkSamplingOptions& sampling, const SkPaint& paint,
                                SkCanvas::SrcRectConstraint constraint) {
    const Transform& l2d = this->localToDeviceTransform();
    int clipIdx = 0;
    for (int i = 0; i < count; ++i) {
        const auto& e = SK_UNSAFE_TODO(set[i]);
        const SkRect imgBounds = SkRect::Make(e.fImage->bounds());
        auto cl = skia_rs_graphite_device_clamp_image_set_src_dst(
                to_rs_rect(imgBounds), to_rs_rect(e.fSrcRect), to_rs_rect(e.fDstRect));
        SkRect dstToDraw = from_rs_rect(cl.clamped_dst);
        if (!dstToDraw.isEmpty()) {
            SkMatrix lm;
            lm.set9(cl.local_matrix_9);
            PaintParams::SimpleImage imgShader{
                    e.fImage.get(), &lm,
                    constraint == SkCanvas::kStrict_SrcRectConstraint ? from_rs_rect(cl.clamped_src)
                                                                      : imgBounds,
                    sampling};
            auto flags = static_cast<EdgeAAQuad::Flags>(e.fAAFlags);
            EdgeAAQuad quad = e.fHasClip ? EdgeAAQuad(SK_UNSAFE_TODO(dstClips + clipIdx), flags)
                                         : EdgeAAQuad(dstToDraw, flags);
            const SkMatrix* xm = e.fMatrixIndex < 0 ? nullptr
                                                    : SK_UNSAFE_TODO(&preViewMatrices[e.fMatrixIndex]);
            this->drawGeometry(xm ? l2d.concat(SkM44(*xm)) : l2d, Geometry(quad),
                               PaintParams(paint, imgShader, e.fAlpha), DefaultFillStyle());
        }
        clipIdx += 4 * e.fHasClip;
    }
}

void Device::drawImageRect(const SkImage* img, const SkRect* src, const SkRect& dst,
                           const SkSamplingOptions& sampling, const SkPaint& paint,
                           SkCanvas::SrcRectConstraint constraint) {
    SkCanvas::ImageSetEntry e{sk_ref_sp(img), src ? *src : SkRect::Make(img->bounds()), dst, 1.f,
                              SkCanvas::kAll_QuadAAFlags};
    if (!paint.isAntiAlias()) {
        snap_src_and_dst_rect_to_pixels(this->localToDeviceTransform(), &e.fSrcRect, &e.fDstRect);
    }
    this->drawEdgeAAImageSet(&e, 1, nullptr, nullptr, sampling, paint, constraint);
}

sktext::gpu::AtlasDrawDelegate Device::atlasDelegate() {
    return [&](const sktext::gpu::AtlasSubRun* sr, SkPoint orig, const SkPaint& p,
               sk_sp<SkRefCnt> storage, sktext::gpu::RendererData rd) {
        this->drawAtlasSubRun(sr, orig, p, std::move(storage), rd);
    };
}

void Device::onDrawGlyphRunList(SkCanvas* canvas, const sktext::GlyphRunList& list,
                                const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    fRecorder->priv().textBlobCache()->drawGlyphRunList(
            canvas, this->localToDevice(), list, paint, this->strikeDeviceInfo(),
            this->atlasDelegate());
}

void Device::drawAtlasSubRun(const sktext::gpu::AtlasSubRun* subRun, SkPoint drawOrigin,
                             const SkPaint& paint, sk_sp<SkRefCnt> storage,
                             sktext::gpu::RendererData rd) {
    ASSERT_SINGLE_OWNER
    const SkBlender* pb = subRun->maskFormat() == MaskFormat::kARGB
            ? GetBlendModeSingleton(SkBlendMode::kDstIn) : nullptr;
    const PaintParams pp(paint, pb, false, SkToBool(pb));
    const bool linearGamma = this->imageInfo().colorSpace() &&
                             this->imageInfo().colorSpace()->gammaIsLinear();
    const Transform& l2d = this->localToDeviceTransform();
    if (!subRun->glyphVector().hasBackendData()) {
        subRun->glyphVector().initBackendData<GlyphData>(
                this->recorder()->priv().strikeCache(), this->recorder(), rd);
    }
    auto [bounds, maskToDev] = subRun->vertexFiller().boundsAndDeviceMatrix(
            l2d, drawOrigin, fRecorder->priv().caps()->supportBilerpFromGlyphAtlas());
    if (bounds.isEmpty()) return;

    const int end = subRun->glyphCount();
    for (int cur = 0; cur < end;) {
        int drawn = 0;
        this->drawGeometry(l2d,
                           Geometry(SubRunData(subRun, storage, bounds, SkM44{maskToDev}, cur, 0,
                                               SkPaintPriv::ComputeLuminanceColor(paint),
                                               linearGamma, this->surfaceProps().pixelGeometry(),
                                               fRecorder)),
                           pp, DefaultFillStyle(), &drawn);
        if (drawn == 0) return;
        cur += drawn;
        if (cur < end) {
            TRACE_EVENT_INSTANT0("skia.gpu", "Glyph atlas full", TRACE_EVENT_SCOPE_NAME_THREAD);
            fRecorder->priv().flushTrackedDevices(SK_DUMP_TASKS_CODE("Device::drawAtlasSubRun"));
        }
    }
}

void Device::drawGeometryWithPathEffect(const Transform& l2d, Geometry&& g, const PaintParams& p,
                                        SkStrokeRec style, const SkPathEffect* pe) {
    if (pe && l2d.valid()) {
        float maxScale = l2d.maxScaleFactor();
        if (l2d.type() == Transform::Type::kPerspective) {
            auto b = g.bounds();
            maxScale = std::max({std::get<1>(l2d.scaleFactors({b.left(), b.top()})),
                                 std::get<1>(l2d.scaleFactors({b.right(), b.top()})),
                                 std::get<1>(l2d.scaleFactors({b.right(), b.bot()})),
                                 std::get<1>(l2d.scaleFactors({b.left(), b.bot()}))});
        }
        style.setResScale(maxScale);
        SkPathBuilder builder;
        if (pe->filterPath(&builder, g.shape().asPath(), &style, nullptr, l2d)) {
            SkPath dst = builder.detach();
            dst.setIsVolatile(true);
            g.setShape(Shape(dst));
        } else {
            SKIA_LOG_W("Path effect failed to apply, drawing original path.");
        }
    }
    this->drawGeometry(l2d, std::move(g), p, style);
}

void Device::drawGeometry(const Transform& l2d, Geometry&& geometry, const PaintParams& paint,
                          SkStrokeRec style, int* subRunGlyphsDrawn) {
    ASSERT_SINGLE_OWNER
    if (subRunGlyphsDrawn) *subRunGlyphsDrawn = 0;
    struct Cleanup { DrawContext* dc; ~Cleanup() { dc->discardScratchReadDependencies(); } } _{fDC.get()};

    if (!l2d.valid()) { SKIA_LOG_W("Skipping draw with non-invertible/non-finite transform."); return; }
    if (geometry.isShape() && l2d.type() == Transform::Type::kPerspective &&
        !is_simple_shape(geometry.shape(), l2d, style.getStyle())) {
        SkPath p = geometry.shape().asPath().makeTransform(l2d.matrix().asM33());
        p.setIsVolatile(true);
        this->drawGeometry(Transform::Identity(), Geometry(Shape(p)), paint, style);
        return;
    }
    if (geometry.isShape() && geometry.shape().inverted() && style.isHairlineStyle()) {
        geometry.shape().setInverted(false);
    }

    ScopedDrawBuilder sdb(fRecorder);
    ClipStack::ElementList clipElements;
    Clip clip = fClip.visitClipStackForDraw(l2d, &geometry, &style, &clipElements);
    if (clip.isClippedOut()) return;

    auto [renderer, pathAtlas] = this->chooseRenderer(l2d, geometry, style, clip.transformedShapeBounds());
    if (!renderer && !pathAtlas) { SKIA_LOG_W("Skipping draw with no supported renderer or PathAtlas."); return; }
    if (!renderer || renderer->outsetBoundsForAA()) clip.outsetBoundsForAA();
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (renderer && renderer->step(0).renderStepID() == RenderStep::RenderStepID::kEndCap) {
        clip.outsetBoundsToGrid();
    }
#endif

    ShadingParams shading{fRecorder->priv().caps(), paint, clip.nonMSAAClip(), clip.shader(),
                          renderer ? renderer->coverage() : Coverage::kSingleChannel,
                          fDC->target().proxy()->format()};
    SkStrokeRec::Style styleType = style.getStyle();
    int numSteps = 1;
    if (renderer) {
        numSteps = renderer->numRenderSteps();
#if defined(SK_ENABLE_SPARSE_STRIPS)
        if (renderer->step(0).renderStepID() == RenderStep::RenderStepID::kEndCap) {
            numSteps += fRecorder->priv().rendererProvider()->sparseStripsWideTile()->numRenderSteps();
        } else
#endif
        if (styleType == SkStrokeRec::kFill_Style && renderer->useNonAAInnerFill()) {
            numSteps += fRecorder->priv().rendererProvider()->nonAABounds()->numRenderSteps();
        }
    }

#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (renderer && renderer->step(0).renderStepID() == RenderStep::RenderStepID::kEndCap) {
        if (!fStripGenerator->processGeometry(geometry.shape().asPath(), l2d.matrix().asM33(),
                                              clip.drawBounds().asSkIRect()) ||
            (fStripGenerator->ends().empty() && fStripGenerator->wides().empty())) return;
        if (fStripGenerator->hasNullCaps()) {
            fRecorder->priv().flushTrackedDevices(SK_DUMP_TASKS_CODE("Device::drawGeometry Flush Before Draw"));
            if (!fStripGenerator->cleanupNullCaps()) return;
        }
    }
#endif

    DstReadStrategy dstRead = shading.dstReadRequired() ? fDC->dstReadStrategy() : DstReadStrategy::kNoneRequired;
    const bool needsFlush = this->needsFlushBeforeDraw(numSteps, clipElements, dstRead);
    if (needsFlush) {
        if (skia_rs_graphite_device_exceeds_single_pass_render_steps(numSteps, clipElements.size())) {
            SKIA_LOG_W("Skipping draw: clip stack requires too many render steps for a single pass.");
            return;
        }
        if (pathAtlas) fRecorder->priv().flushTrackedDevices(SK_DUMP_TASKS_CODE("Device::drawGeometry Flush Before Draw"));
        else           this->flushPendingWork(nullptr);
    }

    SkEnumBitMask<KeyGenFlags> kgFlags = KeyGenFlags::kDefault;
    if (renderer && (renderer->useNonAAInnerFill() || renderer->coverage() == Coverage::kNone)) {
        kgFlags |= KeyGenFlags::kPreferFixedSrcBlend;
    }
    if (geometry.isMesh()) kgFlags |= KeyGenFlags::kDisableSamplingOptimization;
    KeyContext kc{fRecorder, fDC.get(), sdb.builder(), sdb.gatherer(), l2d.matrix(),
                  clip.drawBounds().asSkRect(), fDC->colorInfo(), kgFlags, paint.color()};
    auto keyRes = shading.toKey(kc);
    if (!keyRes) { SKIA_LOG_W("Key context creation failed in Device::drawGeometry, draw dropped!"); return; }
    auto [paintID, dstUsage] = *keyRes;

    if (dstUsage == DstUsage::kNone && geometry.isShape() && geometry.shape().isFloodFill() &&
        !fDC->target().proxy()->isFullyLazy() && clipElements.empty() &&
        clip.scissor().contains(this->bounds())) {
        if (fCurrentDepth != DrawOrder::kClearDepth) {
            if (!fRecorder->priv().caps()->useDrawListLayer()) {
                fColorDepthBoundsManager->reset();
                fDisjointStencilSet->reset();
            }
            fCurrentDepth = DrawOrder::kClearDepth;
        }
        if (auto c = extract_paint_color(paint, fDC->colorInfo())) { fDC->clear(*c); return; }
        fDC->discard();
    }

    if (pathAtlas) {
        std::optional<CoverageMaskShape> mask;
        std::tie(renderer, mask) = pathAtlas->addShape(clip, geometry.shape(), l2d, style);
        if (!mask && !needsFlush) {
            fRecorder->priv().flushTrackedDevices(SK_DUMP_TASKS_CODE("Device::drawGeometry Atlas Flush"));
            std::tie(renderer, mask) = pathAtlas->addShape(clip, geometry.shape(), l2d, style);
        }
        if (!mask) { SKIA_LOG_E("Failed to add shape to atlas!"); return; }
        geometry.setCoverageMaskShape(*mask);
        styleType = SkStrokeRec::kFill_Style;
        fAtlasedPathCount++;
    } else if (geometry.isSubRun()) {
        const SubRunData& srd = geometry.subRunData();
        auto& gv = srd.subRun()->glyphVector();
        auto& gd = gv.accessBackendData<GlyphData>();
        int begin = srd.startGlyphIndex(), end = srd.subRun()->glyphCount();
        auto [ok, regen] = gd.regenerateAtlas(begin, end, gv, fRecorder);
        if (ok && regen == 0) {
            fRecorder->priv().flushTrackedDevices(SK_DUMP_TASKS_CODE("Device::drawGeometry Glyph Atlas Flush"));
            std::tie(ok, regen) = gd.regenerateAtlas(begin, end, gv, fRecorder);
        }
        if (!ok || regen == 0) return;
        geometry.setGlyphCount(regen);
        *subRunGlyphsDrawn = regen;
    }

    const bool avoidDepth = fDC->avoidDepth();
    fCurrentDepth = fCurrentDepth.next();
    DrawOrder order(fCurrentDepth);
    Rect innerFill = Rect::InfiniteInverted();
    if ((dstUsage & DstUsage::kDstOnlyUsedByRenderer) && styleType == SkStrokeRec::kFill_Style &&
        renderer->useNonAAInnerFill() && !avoidDepth) {
        innerFill = get_inner_bounds(geometry, l2d);
        if (!innerFill.isEmptyNegativeOrNaN()) fCurrentDepth = fCurrentDepth.next();
    }

    auto [clipOrder, clipLayer] = fClip.updateClipStateForDraw(
            clip, clipElements, fColorDepthBoundsManager.get(), fCurrentDepth);
    order.dependsOnPaintersOrder(clipOrder);

    bool useDLL = fRecorder->priv().caps()->useDrawListLayer();
    if (!useDLL) {
        if ((dstUsage & DstUsage::kDependsOnDst) || avoidDepth) {
            order.dependsOnPaintersOrder(fColorDepthBoundsManager->getMostRecentDraw(clip.drawBounds()));
        }
        if (renderer->depthStencilFlags() & DepthStencilFlags::kStencil) {
            order.dependsOnStencil(fDisjointStencilSet->add(order.paintOrder(), clip.drawBounds()));
        } else if (!(dstUsage & DstUsage::kDependsOnDst) && styleType == SkStrokeRec::kFill_Style &&
                   !avoidDepth && ((geometry.isEdgeAAQuad() && geometry.edgeAAQuad().isRect()) ||
                                   (geometry.isShape() && geometry.shape().isRect()))) {
            order.reverseDepthAsStencil();
        }
    }

#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (renderer->step(0).renderStepID() == RenderStep::RenderStepID::kEndCap) {
        const auto* rp = fRecorder->priv().rendererProvider();
        if (!fStripGenerator->ends().empty())
            fDC->recordDraw(rp->sparseStripsEndCap(), l2d, Geometry(fStripGenerator->ends()),
                            clip, order, paintID, dstUsage, sdb.gatherer(), nullptr, clipLayer);
        if (!fStripGenerator->wides().empty())
            fDC->recordDraw(rp->sparseStripsWideTile(), l2d, Geometry(fStripGenerator->wides()),
                            clip, order, paintID, dstUsage, sdb.gatherer(), nullptr, clipLayer);
    } else
#endif
    {
        if (fCurrentDepth == order.depth().next()) {
            DrawOrder noCov{fCurrentDepth};
            noCov.dependsOnPaintersOrder(clipOrder);
            noCov.reverseDepthAsStencil();
            fDC->recordDraw(fRecorder->priv().rendererProvider()->nonAABounds(), l2d,
                            Geometry(Shape(innerFill)), clip, noCov,
                            shading.optimizeForOpacity(kc, paintID), DstUsage::kNone,
                            sdb.gatherer(), nullptr, clipLayer);
            order.dependsOnPaintersOrder(noCov.paintOrder());
        }
        StrokeStyle stroke(style.getWidth(), style.getMiter(), style.getJoin(), style.getCap());
        fDC->recordDraw(renderer, l2d, geometry, clip, order, paintID, dstUsage, sdb.gatherer(),
                        styleType == SkStrokeRec::kFill_Style ? nullptr : &stroke, clipLayer);
    }
    fDC->commitScratchReadDependencies(fRecorder);
    if (!useDLL) fColorDepthBoundsManager->recordDraw(clip.drawBounds(), order.paintOrder());
}

void Device::drawClipShape(const Transform& l2d, const Shape& shape, const Clip& clip, DrawOrder order) {
    ScopedDrawBuilder sdb(fRecorder);
    auto* r = this->chooseMSAARenderer(shape, DefaultFillStyle(), clip.transformedShapeBounds());
    if (!r) { SKIA_LOG_W("Skipping clip with no supported path renderer."); return; }
    if (!fRecorder->priv().caps()->useDrawListLayer() &&
        (r->depthStencilFlags() & DepthStencilFlags::kStencil)) {
        order.dependsOnStencil(fDisjointStencilSet->add(order.paintOrder(), clip.drawBounds()));
    }
    if (l2d.type() == Transform::Type::kPerspective) {
        fDC->recordDraw(r, Transform::Identity(), Geometry(Shape(shape.asPath().makeTransform(l2d.matrix().asM33()))),
                        clip, order, UniquePaintParamsID::Invalid(), DstUsage::kNone, sdb.gatherer(), nullptr);
    } else {
        fDC->recordDraw(r, l2d, Geometry(shape), clip, order, UniquePaintParamsID::Invalid(),
                        DstUsage::kNone, sdb.gatherer(), nullptr);
    }
    if (order.depth() > fCurrentDepth) fCurrentDepth = order.depth();
}

std::pair<DrawParams*, Layer*> Device::drawClipShapeImmediate(const Transform& l2d, const Shape& shape,
                                                              const Clip& clip, DrawOrder order) {
    ScopedDrawBuilder sdb(fRecorder);
    auto* r = this->chooseMSAARenderer(shape, DefaultFillStyle(), clip.transformedShapeBounds());
    if (!r) { SKIA_LOG_W("Skipping clip with no supported path renderer."); return {nullptr, {}}; }
    if (l2d.type() == Transform::Type::kPerspective) {
        return fDC->recordDraw(r, Transform::Identity(),
                               Geometry(Shape(shape.asPath().makeTransform(l2d.matrix().asM33()))),
                               clip, order, UniquePaintParamsID::Invalid(), DstUsage::kNone,
                               sdb.gatherer(), {});
    }
    return fDC->recordDraw(r, l2d, Geometry(shape), clip, order, UniquePaintParamsID::Invalid(),
                           DstUsage::kNone, sdb.gatherer(), {});
}

void Device::updateNextDepthForClipping(PaintersDepth d) {
    if (d > fCurrentDepth) fCurrentDepth = d;
}

std::pair<const Renderer*, PathAtlas*> Device::chooseRenderer(const Transform& l2d, const Geometry& g,
                                                              const SkStrokeRec& style,
                                                              const Rect& drawBounds) const {
    const RendererProvider* rp = fRecorder->priv().rendererProvider();
    SkStrokeRec::Style styleType = style.getStyle();
    if (g.isSubRun()) {
        auto rd = g.subRunData().rendererData();
        if (!rd.isSDF) return {rp->bitmapText(rd.isLCD, rd.maskFormat), nullptr};
        return {rp->sdfText(rd.isLCD && g.subRunData().pixelGeometry() != kUnknown_SkPixelGeometry), nullptr};
    }
    if (g.isVertices()) {
        SkVerticesPriv info(g.vertices()->priv());
        return {rp->vertices(info.hasColors(), info.hasTexCoords()), nullptr};
    }
    if (g.isMesh())              return {rp->mesh(), nullptr};
    if (g.isCoverageMaskShape()) return {rp->coverageMask(), nullptr};
    if (g.isAnalyticBlur())      return {rp->analyticBlur(), nullptr};
    if (g.isAnalyticRRectBlur()) return {rp->analyticRRectBlur(), nullptr};
    if (g.isEdgeAAQuad()) {
        const EdgeAAQuad& q = g.edgeAAQuad();
#if defined(SK_SKIP_PIXELALIGNED_QUAD_CHECK_GRAPHITE)
        bool nonAA = q.isRect() && q.edgeFlags() == EdgeAAQuad::Flags::kNone;
#else
        FfiTransform t = to_rs_transform(l2d);
        bool nonAA = skia_rs_graphite_device_choose_edge_aa_quad_renderer(
                q.isRect(), static_cast<uint8_t>(q.edgeFlags().value()), to_rs_grect(q.bounds()), &t) == 6;
#endif
        return {nonAA ? rp->nonAABounds() : rp->perEdgeAAQuad(), nullptr};
    }
    if (!g.isShape()) return {nullptr, nullptr};

    const Shape& s = g.shape();
    if (is_simple_shape(s, l2d, styleType)) {
        FfiTransform t = to_rs_transform(l2d);
        bool aligned = s.isRect() && style.isFillStyle() &&
                       skia_rs_graphite_device_is_pixel_aligned(to_rs_grect(s.rect()), &t);
        return {(s.isEmpty() || aligned) ? rp->nonAABounds() : rp->analyticRRect(), nullptr};
    }
    if (s.isArc()) {
        FfiTransform t = to_rs_transform(l2d);
        if (skia_rs_graphite_device_can_use_circular_arc_renderer(
                    s.arc().sweepAngle(), s.arc().oval().width(), s.arc().oval().height(),
                    s.arc().isWedge(), &t, to_rs_grect(drawBounds),
                    static_cast<int32_t>(styleType), static_cast<uint8_t>(style.getCap()))) {
            return {rp->circularArc(), nullptr};
        }
    }

    AtlasProvider* ap = fRecorder->priv().getOrCreateAtlasProvider();
    PathRendererStrategy strat = rp->pathRendererStrategy();
    PathAtlas* computeAtlas = nullptr;
    bool computeSuit = false;
    if (strat == PathRendererStrategy::kComputeAnalyticAA ||
        strat == PathRendererStrategy::kComputeMSAA16 ||
        strat == PathRendererStrategy::kComputeMSAA8) {
        computeAtlas = fDC->getComputePathAtlas(fRecorder);
        computeSuit = computeAtlas->isSuitableForAtlasing(drawBounds, fClip.conservativeBounds());
    }
#if defined(SK_ENABLE_SPARSE_STRIPS)
    constexpr bool kSparseStrips = true;
#else
    constexpr bool kSparseStrips = false;
#endif
    uint8_t choice = skia_rs_graphite_device_choose_path_strategy_renderer(
            static_cast<uint8_t>(strat), computeSuit, fAtlasedPathCount,
            fRecorder->priv().caps()->minPathSizeForMSAA(), to_rs_grect(drawBounds), kSparseStrips,
            static_cast<int32_t>(styleType), s.convex(), s.inverted(), s.isPath(),
            s.isPath() ? s.path().countVerbs() : 0);
    if (choice == 12) return {nullptr, computeAtlas};
    if (choice == 13) return {nullptr, ap->getRasterPathAtlas()};
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (choice == 14) return {rp->sparseStripsEndCap(), nullptr};
#endif
    if (const Renderer* mr = map_msaa_choice(rp, s, choice)) return {mr, nullptr};
    return {this->chooseMSAARenderer(s, style, drawBounds), nullptr};
}

const Renderer* Device::chooseMSAARenderer(const Shape& s, const SkStrokeRec& style,
                                           const Rect& drawBounds) const {
    uint8_t choice = skia_rs_graphite_device_choose_msaa_renderer(
            static_cast<int32_t>(style.getStyle()), s.convex(), s.inverted(), s.isPath(),
            s.isPath() ? s.path().countVerbs() : 0, to_rs_grect(drawBounds));
    const Renderer* r = map_msaa_choice(fRecorder->priv().rendererProvider(), s, choice);
    SkASSERT(r);
    return r;
}

sk_sp<Task> Device::lastDrawTask() const { SkASSERT(this->isScratchDevice()); return fLastTask; }

void Device::flushPendingWork(DrawContext* dc) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    if (fDC->modifiesTarget() && fMustFlushDependencies) {
        fMustFlushDependencies = false;
        fRecorder->priv().flushTrackedDevices(fDC->target().proxy());
    }
    SkDEBUGCODE(fIsFlushing = true;)
    this->internalFlush();
    sk_sp<Task> task = fDC->snapDrawTask();
    if (dc) {
        dc->recordDependency(std::move(task));
    } else {
        fLastTask = this->isScratchDevice() ? task : nullptr;
        if (task) fRecorder->priv().add(std::move(task));
    }
    SkDEBUGCODE(fIsFlushing = false;)
}

void Device::resetStorageCache() { fDC->storageContext()->resetCache(); }

void Device::internalFlush() {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    ASSERT_SINGLE_OWNER
    fRecorder->priv().recordAtlasProviderUploads(fDC.get());
    fClip.recordDeferredClipDraws();
    fDC->flush(fRecorder);
    fColorDepthBoundsManager->reset();
    fDisjointStencilSet->reset();
    fCurrentDepth = DrawOrder::kClearDepth;
    fAtlasedPathCount = 0;
    fRecorder->priv().compactAtlasProvider();
}

bool Device::needsFlushBeforeDraw(int numSteps, SkSpan<const ClipStack::Element* const> clips,
                                  DstReadStrategy dstRead) {
    int nClips = fRecorder->priv().caps()->useDrawListLayer()
            ? ClipStack::CountPendingElementDraws(clips) : fClip.maxDeferredClipDraws();
    return skia_rs_graphite_device_needs_flush_before_draw(
            fDC->pendingRenderSteps(), numSteps, nClips, static_cast<uint8_t>(dstRead));
}

void Device::drawSpecial(SkSpecialImage* special, const SkMatrix& l2d,
                         const SkSamplingOptions& sampling, const SkPaint& paint,
                         SkCanvas::SrcRectConstraint constraint) {
    sk_sp<SkImage> img = special->asImage();
    if (!img || !as_IB(img)->isGraphiteBacked()) return;
    SkRect src = SkRect::Make(special->subset()), dst = SkRect::MakeIWH(special->width(), special->height());
    SkMatrix lm = *SkMatrix::Rect2Rect(src, dst);
    PaintParams::SimpleImage imgShader{
            img.get(), &lm,
            constraint == SkCanvas::kStrict_SrcRectConstraint ? src : SkRect::Make(img->bounds()),
            sampling};
    this->drawGeometry(Transform(SkM44(l2d)),
                       Geometry(EdgeAAQuad(dst, paint.isAntiAlias() ? EdgeAAQuad::Flags::kAll
                                                                    : EdgeAAQuad::Flags::kNone)),
                       PaintParams(paint, imgShader), DefaultFillStyle());
}

void Device::drawCoverageMask(const SkSpecialImage* mask, const SkMatrix& maskToDev,
                              const SkSamplingOptions&, const SkPaint& paint) {
    auto view = AsView(mask->asImage());
    if (!view) return;
    static_cast<Image_Base*>(mask->asImage().get())->notifyInUse(fRecorder, fDC.get());
    CoverageMaskShape cms{Shape{Rect::WH((float)mask->width(), (float)mask->height())},
                          view.refProxy(), SkM44(maskToDev),
                          {mask->subset().topLeft(), mask->dimensions()}};
    this->drawGeometry(this->localToDeviceTransform(), Geometry(cms), PaintParams(paint),
                       DefaultFillStyle());
}

sk_sp<SkSpecialImage> Device::snapSpecial(const SkIRect& subset, bool forceCopy) {
    sk_sp<Image> img;
    SkIRect finalSub;
    if (forceCopy || !this->isTexturable()) {
        img = this->makeImageCopy(subset, Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kApprox);
        finalSub = SkIRect::MakeSize(subset.size());
    } else {
        if (fRecorder) this->flushPendingWork(nullptr);
        img = Image::WrapDevice(sk_ref_sp(this));
        finalSub = subset;
    }
    return img ? SkSpecialImages::MakeGraphite(fRecorder, finalSub, std::move(img), this->surfaceProps())
               : nullptr;
}

sk_sp<skif::Backend> Device::createImageFilteringBackend(const SkSurfaceProps& p, SkColorType ct) const {
    return skif::MakeGraphiteBackend(fRecorder, p, ct);
}
const TextureProxyView& Device::target() const { return fDC->target(); }
bool Device::isTexturable() const { return fDC->isTexturable(); }
bool Device::isScratchDevice() const {
    const TextureProxy* p = fDC->target().proxy();
    return !p->isInstantiated() && !p->isLazy();
}

sk_sp<sktext::gpu::Slug> Device::convertGlyphRunListToSlug(const sktext::GlyphRunList& list,
                                                           const SkPaint& paint) {
    return sktext::gpu::SlugImpl::Make(this->localToDevice(), list, paint,
                                       this->strikeDeviceInfo(), SkStrikeCache::GlobalStrikeCache());
}

void Device::drawSlug(SkCanvas* canvas, const sktext::gpu::Slug* slug, const SkPaint& paint) {
    auto* si = static_cast<const sktext::gpu::SlugImpl*>(slug);
    if (si->canDraw(this->localToDevice(), fRecorder->priv().caps()->supportBilerpFromGlyphAtlas())) {
        si->subRuns()->draw(canvas, si->origin(), paint, si, this->atlasDelegate());
    }
}

bool Device::drawBlurredRRect(const SkRRect& rrect, const SkPaint& paint,
                              SkV2 localSigma, float deviceSigma) {
    if (skgpu::BlurIsEffectivelyIdentity(deviceSigma)) {
        this->drawRRect(rrect, paint);
        return true;
    }
    SkRRect rr = rrect;
    if (!paint.isAntiAlias()) {
        const SkMatrix& m = this->localToDevice();
        Rect snapped = rrect.rect();
        if (m.isScaleTranslate()) {
            snapped = snap_rect_to_pixels(this->localToDeviceTransform(), snapped);
        } else {
            SkSize sc;
            SkAssertResult(m.decomposeScale(&sc, nullptr));
            snapped = snap_rect_to_pixels(Transform(SkM44::Scale(sc.width(), sc.height())), snapped);
        }
        rr = SkRRect::MakeRectRadii(snapped.asSkRect(), rrect.radii().data());
    }
#if defined(SK_SUPPORT_LEGACY_GRAPHITE_RRECT_BLUR)
    auto blur = AnalyticBlurMask::Make(this->recorder(), this->localToDeviceTransform(), deviceSigma, rr);
#else
    auto blur = AnalyticRRectBlurMask::Make(this->recorder(), this->localToDeviceTransform(), localSigma, rr);
#endif
    if (!blur) return false;
    this->drawGeometry(this->localToDeviceTransform(), Geometry(*blur), PaintParams(paint),
                       SkStrokeRec(paint));
    return true;
}

}  // namespace skgpu::graphite
