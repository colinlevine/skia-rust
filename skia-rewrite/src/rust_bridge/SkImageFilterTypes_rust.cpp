/*
 * Safe Rust bridge for src/core/SkImageFilterTypes.cpp (GN target :core).
 */

#include "src/core/SkImageFilterTypes.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColor.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPicture.h"
#include "include/core/SkShader.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "src/core/SkBitmapDevice.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkBlurEngine.h"
#include "src/core/SkCanvasPriv.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkDevice.h"
#include "src/core/SkImageFilterCache.h"
#include "src/core/SkImageFilter_Base.h"
#include "src/core/SkKnownRuntimeEffects.h"
#include "src/core/SkTraceEvent.h"
#include "src/effects/colorfilters/SkColorFilterBase.h"
#include "src/rust_bridge/gen/skia_rs_imagefilters.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <utility>

// Complete pointer-only FFI structs declared in skia_rs_imagefilters.h.
struct FilterResultMeta {
    bool hasImage;
    int32_t boundary;
    SkSamplingOptions sampling;
    int32_t tileMode;
    SkMatrix transform;
    bool hasColorFilter, cfAffectsTransparentBlack;
    SkIRect layerBounds;
    SkISize imageDims;
    SkIRect imageSubset;
    SkISize backingDims;
};
struct CropPlan {
    int32_t action, effectiveTileMode;
    SkIRect fittedCrop;
    SkIPoint origin;
    SkMatrix periodicTransform;
    bool doubleClamp;
};
struct TransformPlan {
    int32_t action;
    SkSamplingOptions nextSampling;
    SkIRect resolveBounds;
    bool hasResolveBounds;
};
struct AsShaderPlan { bool needsResolve; uint32_t analysis; SkSamplingOptions finalSampling; };
struct ShaderViewPlan {
    SkMatrix preDecal, postDecal;
    int32_t effectiveTileMode;
    bool usePixelOutset;
    int32_t outset;
    bool strict, requiresDecalInLayerSpace;
    SkRect decalBounds;
};
struct RescaleSetup {
    int32_t action;
    SkIRect visibleLayerBounds;
    SkIPoint origin;
    SkIRect srcRect;
    int32_t tileMode;
    bool cfBorder, deferPeriodicTiling, preResolveDeferredXform;
    int32_t xSteps, ySteps;
    float finalScaleX, finalScaleY;
};
struct RescaleStep {
    int32_t nextXSteps, nextYSteps;
    SkRect dstBoundsF;
    SkIRect dstPixelBounds, sampleBounds;
    int32_t boundary;
    SkMatrix scaleXform;
    SkRect srcSampled;
};
struct TiledBorderDraws { struct { SkRect src, dst; SkMatrix matrix; } pairs[8]; };
struct MakeFromImagePlan {
    int32_t action;
    SkRect srcRect, dstRect;
    SkIRect srcRectInt;
    SkMatrix transform;
    SkIRect dstBounds;
};
struct BlurPlan { bool valid; SkIRect outputBounds, sampleBounds; SkSize rescaleScale; };
struct LowResBlurPlan {
    bool valid;
    SkSize lowResSigma;
    SkIRect srcRelativeOutput, blurOutputBounds;
    int32_t tileMode;
    bool outsetSourceImage;
};

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkM44) == 64);
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkIPoint) == sizeof(IPoint));
static_assert(sizeof(SkSize) == sizeof(Size));
static_assert(sizeof(SkISize) == sizeof(ISize));
static_assert(sizeof(SkSamplingOptions) == sizeof(SamplingOptions));
static_assert(sizeof(skif::Mapping) == 192);
static_assert(sizeof(skif::Vector) == sizeof(FVector));
static_assert(sizeof(skif::IVector) == sizeof(IVector));

namespace skif {

namespace {
inline const ::Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const ::Matrix*>(m); }
inline ::Matrix* as_mat(SkMatrix* m) { return reinterpret_cast<::Matrix*>(m); }
inline const ::M44* as_m44(const SkM44* m) { return reinterpret_cast<const ::M44*>(m); }
inline ::Mapping* as_map(Mapping* m) { return reinterpret_cast<::Mapping*>(m); }
inline const ::Mapping* as_map(const Mapping* m) { return reinterpret_cast<const ::Mapping*>(m); }
inline ::Rect to_rect(SkRect r) { return std::bit_cast<::Rect>(r); }
inline SkRect from_rect(::Rect r) { return std::bit_cast<SkRect>(r); }
inline ::Rect* as_rect(SkRect* r) { return reinterpret_cast<::Rect*>(r); }
inline ::IRect to_irect(SkIRect r) { return std::bit_cast<::IRect>(r); }
inline SkIRect from_irect(::IRect r) { return std::bit_cast<SkIRect>(r); }
inline ::IRect* as_irect(SkIRect* r) { return reinterpret_cast<::IRect*>(r); }
inline ::SkiaRsPoint to_pt(SkPoint p) { return std::bit_cast<::SkiaRsPoint>(p); }
inline SkPoint from_pt(::SkiaRsPoint p) { return std::bit_cast<SkPoint>(p); }
inline ::IPoint to_ipt(SkIPoint p) { return std::bit_cast<::IPoint>(p); }
inline SkIPoint from_ipt(::IPoint p) { return std::bit_cast<SkIPoint>(p); }
inline ::Size to_size(SkSize s) { return std::bit_cast<::Size>(s); }
inline SkSize from_size(::Size s) { return std::bit_cast<SkSize>(s); }
inline ::ISize to_isize(SkISize s) { return std::bit_cast<::ISize>(s); }
inline SkISize from_isize(::ISize s) { return std::bit_cast<SkISize>(s); }
inline ::FVector to_fvec(Vector v) { return std::bit_cast<::FVector>(v); }
inline Vector from_fvec(::FVector v) { return std::bit_cast<Vector>(v); }
inline ::IVector to_ivec(IVector v) { return std::bit_cast<::IVector>(v); }
inline IVector from_ivec(::IVector v) { return std::bit_cast<IVector>(v); }
inline ::SamplingOptions to_samp(const SkSamplingOptions& s) {
    return {s.maxAniso, s.useCubic, s.cubic.B, s.cubic.C,
            static_cast<int32_t>(s.filter), static_cast<int32_t>(s.mipmap)};
}

class RasterBackend : public Backend {
public:
    RasterBackend(const SkSurfaceProps& surfaceProps, SkColorType colorType)
            : Backend(SkImageFilterCache::Get(), surfaceProps, colorType) {}
    sk_sp<SkDevice> makeDevice(SkISize size, sk_sp<SkColorSpace> colorSpace,
                               const SkSurfaceProps* props) const override {
        return SkBitmapDevice::Create(
                SkImageInfo::Make(size, this->colorType(), kPremul_SkAlphaType, std::move(colorSpace)),
                props ? *props : this->surfaceProps());
    }
    sk_sp<SkSpecialImage> makeImage(const SkIRect& subset, sk_sp<SkImage> image) const override {
        return SkSpecialImages::MakeFromRaster(subset, image, this->surfaceProps());
    }
    sk_sp<SkImage> getCachedBitmap(const SkBitmap& data) const override {
        return SkImages::RasterFromBitmap(data);
    }
    const SkBlurEngine* getBlurEngine() const override { return SkBlurEngine::GetRasterBlurEngine(); }
};
}  // namespace

// ============================================================================
// Backend, Stats, Mapping & Rounding
// ============================================================================

Backend::Backend(sk_sp<SkImageFilterCache> cache, const SkSurfaceProps& props, SkColorType ct)
        : fCache(std::move(cache)), fSurfaceProps(props), fColorType(ct) {}
Backend::~Backend() = default;
sk_sp<Backend> MakeRasterBackend(const SkSurfaceProps& props, SkColorType ct) {
    return sk_make_sp<RasterBackend>(props, ct);
}

void Stats::dumpStats() const {
    SkDebugf("ImageFilter Stats:\n"
             "      # visited filters: %d\n           # cache hits: %d\n"
             "   # offscreen surfaces: %d\n # shader-clamped draws: %d\n"
             "   # shader-tiled draws: %d\n",
             fNumVisitedImageFilters, fNumCacheHits, fNumOffscreenSurfaces,
             fNumShaderClampedDraws, fNumShaderBasedTilingDraws);
}

void Stats::reportStats() const {
    TRACE_EVENT_INSTANT2("skia", "ImageFilter Graph Size", TRACE_EVENT_SCOPE_THREAD,
                         "count", fNumVisitedImageFilters, "cache hits", fNumCacheHits);
    TRACE_EVENT_INSTANT1("skia", "ImageFilter Surfaces", TRACE_EVENT_SCOPE_THREAD,
                         "count", fNumOffscreenSurfaces);
    TRACE_EVENT_INSTANT2("skia", "ImageFilter Shader Tiling", TRACE_EVENT_SCOPE_THREAD,
                         "clamp", fNumShaderClampedDraws, "other", fNumShaderBasedTilingDraws);
}

SkIRect RoundOut(SkRect r) { return from_irect(skia_rs_if_round_out(to_rect(r))); }
SkIRect RoundIn(SkRect r)  { return from_irect(skia_rs_if_round_in(to_rect(r))); }

bool Mapping::decomposeCTM(const SkM44& ctm, MatrixCapability capability,
                           const ParameterSpace<SkPoint>& representativePt) {
    return skia_rs_if_mapping_decompose_ctm(
            as_map(this), as_m44(&ctm), static_cast<int32_t>(capability), to_pt(SkPoint(representativePt)));
}
bool Mapping::decomposeCTM(const SkM44& ctm, const SkImageFilter* filter,
                           const ParameterSpace<SkPoint>& representativePt) {
    return this->decomposeCTM(ctm, filter ? as_IFB(filter)->getCTMCapability() : MatrixCapability::kComplex,
                              representativePt);
}
bool Mapping::adjustLayerSpace(const SkM44& layer) {
    return skia_rs_if_mapping_adjust_layer_space(as_map(this), as_m44(&layer));
}

template<> SkRect Mapping::map<SkRect>(const SkRect& g, const SkMatrix& m) { return from_rect(skia_rs_if_mapping_map_rect(to_rect(g), as_mat(&m))); }
template<> SkIRect Mapping::map<SkIRect>(const SkIRect& g, const SkMatrix& m) { return from_irect(skia_rs_if_mapping_map_irect(to_irect(g), as_mat(&m))); }
template<> SkIPoint Mapping::map<SkIPoint>(const SkIPoint& g, const SkMatrix& m) { return from_ipt(skia_rs_if_mapping_map_ipoint(to_ipt(g), as_mat(&m))); }
template<> SkPoint Mapping::map<SkPoint>(const SkPoint& g, const SkMatrix& m) { return from_pt(skia_rs_if_mapping_map_point(to_pt(g), as_mat(&m))); }
template<> Vector Mapping::map<Vector>(const Vector& g, const SkMatrix& m) { return from_fvec(skia_rs_if_mapping_map_vector(to_fvec(g), as_mat(&m))); }
template<> IVector Mapping::map<IVector>(const IVector& g, const SkMatrix& m) { return from_ivec(skia_rs_if_mapping_map_ivector(to_ivec(g), as_mat(&m))); }
template<> SkSize Mapping::map<SkSize>(const SkSize& g, const SkMatrix& m) { return from_size(skia_rs_if_mapping_map_size(to_size(g), as_mat(&m))); }
template<> SkISize Mapping::map<SkISize>(const SkISize& g, const SkMatrix& m) { return from_isize(skia_rs_if_mapping_map_isize(to_isize(g), as_mat(&m))); }
template<> SkMatrix Mapping::map<SkMatrix>(const SkMatrix& m, const SkMatrix& matrix) {
    SkMatrix out;
    skia_rs_if_mapping_map_matrix(as_mat(&m), as_mat(&matrix), as_mat(&out));
    return out;
}

// ============================================================================
// LayerSpace<T>
// ============================================================================

LayerSpace<SkIRect> LayerSpace<SkIRect>::relevantSubset(const LayerSpace<SkIRect> dstRect, SkTileMode tileMode) const {
    return LayerSpace<SkIRect>(from_irect(skia_rs_if_relevant_subset(
            to_irect(fData), to_irect(SkIRect(dstRect)), static_cast<int32_t>(tileMode))));
}
LayerSpace<SkISize> LayerSpace<SkSize>::round() const { return LayerSpace<SkISize>(from_isize(skia_rs_if_size_round(to_size(fData)))); }
LayerSpace<SkISize> LayerSpace<SkSize>::ceil() const  { return LayerSpace<SkISize>(from_isize(skia_rs_if_size_ceil(to_size(fData)))); }
LayerSpace<SkISize> LayerSpace<SkSize>::floor() const { return LayerSpace<SkISize>(from_isize(skia_rs_if_size_floor(to_size(fData)))); }
LayerSpace<SkRect>  LayerSpace<SkMatrix>::mapRect(const LayerSpace<SkRect>& r) const { return LayerSpace<SkRect>(Mapping::map(SkRect(r), fData)); }
LayerSpace<SkIRect> LayerSpace<SkMatrix>::mapRect(const LayerSpace<SkIRect>& r) const { return LayerSpace<SkIRect>(Mapping::map(SkIRect(r), fData)); }
LayerSpace<SkPoint> LayerSpace<SkMatrix>::mapPoint(const LayerSpace<SkPoint>& p) const { return LayerSpace<SkPoint>(Mapping::map(SkPoint(p), fData)); }
LayerSpace<Vector>  LayerSpace<SkMatrix>::mapVector(const LayerSpace<Vector>& v) const { return LayerSpace<Vector>(Mapping::map(Vector(v), fData)); }
LayerSpace<SkSize>  LayerSpace<SkMatrix>::mapSize(const LayerSpace<SkSize>& s) const { return LayerSpace<SkSize>(Mapping::map(SkSize(s), fData)); }

bool LayerSpace<SkMatrix>::inverseMapRect(const LayerSpace<SkRect>& r, LayerSpace<SkRect>* out) const {
    SkRect mapped;
    if (!skia_rs_if_inverse_map_rect(as_mat(&fData), to_rect(SkRect(r)), as_rect(&mapped))) return false;
    *out = LayerSpace<SkRect>(mapped);
    return true;
}
bool LayerSpace<SkMatrix>::inverseMapRect(const LayerSpace<SkIRect>& r, LayerSpace<SkIRect>* out) const {
    SkIRect mapped;
    if (!skia_rs_if_inverse_map_irect(as_mat(&fData), to_irect(SkIRect(r)), as_irect(&mapped))) return false;
    *out = LayerSpace<SkIRect>(mapped);
    return true;
}

// ============================================================================
// FilterResult::AutoSurface & helpers
// ============================================================================

class FilterResult::AutoSurface {
public:
    SK_ONLY_STACK_ALLOCATABLE;
    AutoSurface(const Context& ctx, const LayerSpace<SkIRect>& dstBounds, PixelBoundary boundary,
                bool renderInParameterSpace, const SkSurfaceProps* props = nullptr)
            : fDstBounds(dstBounds), fBoundary(boundary) {
        sk_sp<SkDevice> device;
        SkIRect padded;
        if (skia_rs_if_auto_surface_padded_bounds(to_irect(SkIRect(dstBounds)),
                                                  static_cast<int32_t>(boundary), as_irect(&padded))) {
            fDstBounds = LayerSpace<SkIRect>(padded);
            device = ctx.backend()->makeDevice(SkISize(fDstBounds.size()), ctx.refColorSpace(), props);
        }
        if (!device) return;
        ctx.markNewSurface();
        fCanvas.emplace(std::move(device));
        fCanvas->translate(-fDstBounds.left(), -fDstBounds.top());
        fCanvas->clear(SkColors::kTransparent);
        fCanvas->clipIRect(SkIRect(fBoundary == PixelBoundary::kTransparent ? dstBounds : fDstBounds));
        if (renderInParameterSpace) fCanvas->concat(ctx.mapping().layerMatrix());
    }
    explicit operator bool() const { return fCanvas.has_value(); }
    SkCanvas* canvas() { SkASSERT(fCanvas.has_value()); return &*fCanvas; }
    SkDevice* device() { return SkCanvasPriv::TopDevice(this->canvas()); }
    SkCanvas* operator->() { return this->canvas(); }

    FilterResult snap() {
        if (!fCanvas.has_value()) return {};
        fCanvas->restoreToCount(0);
        this->device()->setImmutable();
        sk_sp<SkSpecialImage> image =
                this->device()->snapSpecial(SkIRect::MakeWH(fDstBounds.width(), fDstBounds.height()));
        fCanvas.reset();
        if (image && fBoundary != PixelBoundary::kUnknown) {
            const int p = kLayerPadding;
            return {image->makeSubset(SkIRect::MakeSize(image->dimensions()).makeInset(p, p)),
                    LayerSpace<SkIPoint>{{fDstBounds.left() + p, fDstBounds.top() + p}}, fBoundary};
        }
        return {image, fDstBounds.topLeft(), PixelBoundary::kUnknown};
    }
private:
    std::optional<SkCanvas> fCanvas;
    LayerSpace<SkIRect> fDstBounds;
    PixelBoundary fBoundary;
};

namespace {
FilterResultMeta pack_meta(const SkSpecialImage* image, int32_t boundary,
                           const SkSamplingOptions& sampling, SkTileMode tileMode,
                           const SkMatrix& transform, const SkColorFilter* colorFilter,
                           const SkIRect& layerBounds) {
    return FilterResultMeta{
            image != nullptr, boundary, sampling, static_cast<int32_t>(tileMode), transform,
            colorFilter != nullptr, colorFilter && as_CFB(colorFilter)->affectsTransparentBlack(),
            layerBounds,
            image ? image->dimensions() : SkISize{0, 0},
            image ? image->subset() : SkIRect::MakeEmpty(),
            image ? image->backingStoreDimensions() : SkISize{0, 0}};
}

void draw_color_filtered_border(SkCanvas* canvas, LayerSpace<SkIRect> border, sk_sp<SkColorFilter> cf) {
    SkPaint cfOnly;
    cfOnly.setColor4f(SkColors::kTransparent);
    cfOnly.setColorFilter(std::move(cf));
#if !defined(SK_USE_SRCOVER_FOR_FILTERS)
    cfOnly.setBlendMode(SkBlendMode::kSrc);
#endif
    SkIRect rects[4];
    skia_rs_if_compute_cf_border_rects(to_irect(SkIRect(border)), as_irect(rects));
    for (int i = 0; i < 4; ++i) canvas->drawIRect(rects[i], cfOnly);
}

void draw_tiled_border(SkCanvas* canvas, SkTileMode tileMode, const SkPaint& paint,
                       const LayerSpace<SkMatrix>& srcToDst, LayerSpace<SkRect> srcBorder,
                       LayerSpace<SkRect> dstBorder) {
    SkASSERT(tileMode != SkTileMode::kDecal);
    TiledBorderDraws draws;
    SkMatrix s2d = SkMatrix(srcToDst);
    skia_rs_if_compute_tiled_border_draws(
            static_cast<int32_t>(tileMode), as_mat(&s2d), to_rect(SkRect(srcBorder)),
            to_rect(SkRect(dstBorder)), &draws);
    for (int i = 0; i < 8; ++i) {
        canvas->save();
        canvas->concat(draws.pairs[i].matrix);
        canvas->drawRect(draws.pairs[i].src, paint);
        canvas->restore();
    }
}
}  // namespace

// ============================================================================
// FilterResult methods
// ============================================================================

sk_sp<SkSpecialImage> FilterResult::imageAndOffset(const Context& ctx, SkIPoint* offset) const {
    auto [image, origin] = this->imageAndOffset(ctx);
    *offset = SkIPoint(origin);
    return image;
}
std::pair<sk_sp<SkSpecialImage>, LayerSpace<SkIPoint>> FilterResult::imageAndOffset(const Context& ctx) const {
    FilterResult resolved = this->resolve(ctx, ctx.desiredOutput());
    return {resolved.fImage, resolved.layerBounds().topLeft()};
}

FilterResult FilterResult::insetForSaveLayer() const {
    if (!fImage) return {};
    SkASSERT(fTileMode == SkTileMode::kDecal);
    FilterResult inset = this->insetByPixels(kLayerPadding);
    SkASSERT(inset.fBoundary == PixelBoundary::kInitialized && inset.fTileMode == SkTileMode::kDecal);
    inset.fBoundary = PixelBoundary::kTransparent;
    return inset;
}

FilterResult FilterResult::insetByPixels(int n) const {
    auto insetBounds = fLayerBounds;
    insetBounds.inset(LayerSpace<SkISize>({n, n}));
    SkASSERT(!insetBounds.isEmpty());
    return this->subset(fLayerBounds.topLeft(), insetBounds);
}

#define PACK_THIS_META() pack_meta(fImage.get(), static_cast<int32_t>(fBoundary), fSamplingOptions, \
                                   fTileMode, SkMatrix(fTransform), fColorFilter.get(), SkIRect(fLayerBounds))

SkEnumBitMask<FilterResult::BoundsAnalysis> FilterResult::analyzeBounds(
        const SkMatrix& xtraTransform, const SkIRect& dstBounds, BoundsScope scope) const {
    auto meta = PACK_THIS_META();
    return SkEnumBitMask<BoundsAnalysis>(static_cast<BoundsAnalysis>(
            skia_rs_if_analyze_bounds(&meta, as_mat(&xtraTransform), to_irect(dstBounds),
                                      static_cast<int32_t>(scope))));
}

void FilterResult::updateTileMode(const Context& ctx, SkTileMode tileMode) {
    if (fImage) {
        fTileMode = tileMode;
        if (tileMode != SkTileMode::kDecal) fLayerBounds = ctx.desiredOutput();
    }
}

FilterResult FilterResult::applyCrop(const Context& ctx, const LayerSpace<SkIRect>& crop,
                                     SkTileMode tileMode) const {
    auto meta = PACK_THIS_META();
    CropPlan plan;
    skia_rs_if_plan_apply_crop(&meta, to_irect(SkIRect(ctx.desiredOutput())), to_irect(SkIRect(crop)),
                               static_cast<int32_t>(tileMode), &plan);
    SkTileMode effTile = static_cast<SkTileMode>(plan.effectiveTileMode);
    switch (plan.action) {
        case 0: return {};
        case 1: return this->applyTransform(ctx, LayerSpace<SkMatrix>(plan.periodicTransform), kDefaultSampling);
        case 2: {
            FilterResult out = this->subset(LayerSpace<SkIPoint>(plan.origin),
                                            LayerSpace<SkIRect>(plan.fittedCrop), plan.doubleClamp);
            out.updateTileMode(ctx, effTile);
            if (out.fBoundary == PixelBoundary::kInitialized || effTile != SkTileMode::kDecal) {
                out.fBoundary = PixelBoundary::kUnknown;
            }
            return out;
        }
        case 3: {
            FilterResult out = *this;
            out.fLayerBounds = LayerSpace<SkIRect>(plan.fittedCrop);
            return out;
        }
        default: {
            FilterResult tiled = this->resolve(ctx, LayerSpace<SkIRect>(plan.fittedCrop), true);
            tiled.updateTileMode(ctx, effTile);
            return tiled;
        }
    }
}

FilterResult FilterResult::applyColorFilter(const Context& ctx, sk_sp<SkColorFilter> colorFilter) const {
    SkASSERT(colorFilter);
    auto meta = PACK_THIS_META();
    auto plan = skia_rs_if_plan_apply_color_filter(
            &meta, to_irect(SkIRect(ctx.desiredOutput())), as_CFB(colorFilter)->affectsTransparentBlack());
    switch (plan.action) {
        case ColorFilterAction_Empty: return {};
        case ColorFilterAction_SolidColor1x1: {
            AutoSurface surface{ctx, LayerSpace<SkIRect>(from_irect(plan.bounds)),
                                PixelBoundary::kInitialized, false};
            if (surface) {
                SkPaint paint;
                paint.setColor4f(SkColors::kTransparent, nullptr);
                paint.setColorFilter(std::move(colorFilter));
#if !defined(SK_USE_SRCOVER_FOR_FILTERS)
                paint.setBlendMode(SkBlendMode::kSrc);
#endif
                surface->drawPaint(paint);
            }
            FilterResult solid = surface.snap();
            solid.updateTileMode(ctx, SkTileMode::kClamp);
            return solid;
        }
        case ColorFilterAction_ResolveAndClamp: {
            FilterResult filtered = this->resolve(ctx, LayerSpace<SkIRect>(from_irect(plan.bounds)), true);
            filtered.fColorFilter = std::move(colorFilter);
            filtered.updateTileMode(ctx, SkTileMode::kClamp);
            return filtered;
        }
        default: {
            FilterResult filtered = *this;
            filtered.fLayerBounds = LayerSpace<SkIRect>(from_irect(plan.bounds));
            filtered.fColorFilter = SkColorFilters::Compose(std::move(colorFilter), fColorFilter);
            return filtered;
        }
    }
}

FilterResult FilterResult::applyTransform(const Context& ctx, const LayerSpace<SkMatrix>& transform,
                                          const SkSamplingOptions& sampling) const {
    auto meta = PACK_THIS_META();
    SkMatrix xform = SkMatrix(transform);
    TransformPlan plan;
    skia_rs_if_plan_apply_transform(&meta, to_irect(SkIRect(ctx.desiredOutput())),
                                    as_mat(&xform), to_samp(sampling), &plan);
    if (plan.action == 0) return {};
    FilterResult transformed;
    if (plan.action == 1) {
        transformed = *this;
    } else {
        if (plan.hasResolveBounds) transformed = this->resolve(ctx, LayerSpace<SkIRect>(plan.resolveBounds));
        if (!transformed.fImage) return {};
    }
    transformed.fSamplingOptions = plan.nextSampling;
    transformed.fTransform.postConcat(transform);
    transformed.fLayerBounds = transform.mapRect(transformed.fLayerBounds);
    return LayerSpace<SkIRect>::Intersects(transformed.fLayerBounds, ctx.desiredOutput()) ? transformed : FilterResult{};
}

FilterResult FilterResult::resolve(const Context& ctx, LayerSpace<SkIRect> dstBounds,
                                   bool preserveDstBounds) const {
    auto meta = PACK_THIS_META();
    auto plan = skia_rs_if_plan_resolve(&meta, to_irect(SkIRect(dstBounds)), preserveDstBounds);
    if (plan.action == ResolveAction_Empty) return {nullptr, {}};
    if (plan.action == ResolveAction_Subset) {
        return this->subset(LayerSpace<SkIPoint>(from_ipt(plan.origin)),
                            LayerSpace<SkIRect>(from_irect(plan.dst_bounds)));
    }
    SkSurfaceProps props = {};
    AutoSurface surface{ctx, LayerSpace<SkIRect>(from_irect(plan.dst_bounds)),
                        static_cast<PixelBoundary>(plan.boundary), false, &props};
    if (surface) this->draw(ctx, surface.device(), false);
    return surface.snap();
}

FilterResult FilterResult::subset(const LayerSpace<SkIPoint>& knownOrigin,
                                  const LayerSpace<SkIRect>& subsetBounds,
                                  bool clampSrcIfDisjoint) const {
    auto plan = skia_rs_if_plan_subset(to_isize(fImage->dimensions()), to_ipt(SkIPoint(knownOrigin)),
                                       to_irect(SkIRect(subsetBounds)), clampSrcIfDisjoint);
    if (!plan.valid) return {};
    FilterResult result{fImage->makeSubset(from_irect(plan.image_subset_rel)),
                        LayerSpace<SkIPoint>(from_ipt(plan.origin))};
    result.fColorFilter = fColorFilter;
    result.fBoundary = static_cast<PixelBoundary>(skia_rs_if_subset_pixel_boundary(
            to_irect(fImage->subset()), to_irect(result.fImage->subset()), static_cast<int32_t>(fBoundary)));
    return result;
}

void FilterResult::draw(const Context& ctx, SkDevice* target, const SkBlender* blender) const {
    SkAutoDeviceTransformRestore adtr{target, ctx.mapping().layerToDevice()};
    this->draw(ctx, target, true, blender);
}

void FilterResult::draw(const Context& ctx, SkDevice* device, bool preserveDeviceState,
                        const SkBlender* blender) const {
    const bool blendAffectsTB = blender && as_BB(blender)->affectsTransparentBlack();
    if (!fImage) {
        if (blendAffectsTB) {
            SkPaint clear;
            clear.setColor4f(SkColors::kTransparent);
            clear.setBlender(sk_ref_sp(blender));
            device->drawPaint(clear);
        }
        return;
    }
    auto analysis = this->analyzeBounds(device->localToDevice(), device->devClipBounds(),
                                        blendAffectsTB ? BoundsScope::kShaderOnly : BoundsScope::kCanDrawDirectly);
    if (analysis & BoundsAnalysis::kRequiresLayerCrop) {
        if (blendAffectsTB) {
            LayerSpace<SkIRect> dstBounds;
            if (LayerSpace<SkMatrix>(device->localToDevice()).inverseMapRect(
                        LayerSpace<SkIRect>(device->devClipBounds()), &dstBounds)) {
                this->resolve(ctx, dstBounds).draw(ctx, device, preserveDeviceState, blender);
            }
            return;
        }
        if (preserveDeviceState) device->pushClipStack();
        device->clipRect(SkRect::Make(SkIRect(fLayerBounds)), SkClipOp::kIntersect, true);
    }

    const SkMatrix transformMat = SkMatrix(fTransform), devMat = device->localToDevice();
    const bool pixelAligned = skia_rs_if_is_nearly_integer_translation(as_mat(&transformMat), nullptr) &&
                              skia_rs_if_is_nearly_integer_translation(as_mat(&devMat), nullptr);
    SkSamplingOptions sampling = (fSamplingOptions == kDefaultSampling && pixelAligned) ? SkSamplingOptions{} : fSamplingOptions;

    if (analysis & BoundsAnalysis::kHasLayerFillingEffect ||
        (blendAffectsTB && (analysis & BoundsAnalysis::kDstBoundsNotCovered))) {
        SkPaint paint;
        if (!preserveDeviceState && !blender) {
#if !defined(SK_USE_SRCOVER_FOR_FILTERS)
            paint.setBlendMode(SkBlendMode::kSrc);
#endif
        } else {
            paint.setBlender(sk_ref_sp(blender));
        }
        paint.setShader(this->getAnalyzedShaderView(ctx, sampling, analysis));
        device->drawPaint(paint);
    } else {
        SkPaint paint;
        paint.setBlender(sk_ref_sp(blender));
        paint.setColorFilter(fColorFilter);
        SkMatrix netTransform = SkMatrix::Concat(device->localToDevice(), SkMatrix(fTransform));
        if (this->canClampToTransparentBoundary(analysis) && fSamplingOptions == kDefaultSampling) {
            SkASSERT(!(analysis & BoundsAnalysis::kRequiresShaderTiling));
            if (!preserveDeviceState && !blender) {
#if !defined(SK_USE_SRCOVER_FOR_FILTERS)
                paint.setBlendMode(SkBlendMode::kSrc);
#endif
            }
            netTransform.preTranslate(-1.f, -1.f);
            device->drawSpecial(fImage->makePixelOutset().get(), netTransform, sampling, paint,
                                (kLayerPadding > 1 || pixelAligned) ? SkCanvas::kFast_SrcRectConstraint
                                                                    : SkCanvas::kStrict_SrcRectConstraint);
        } else {
            paint.setAntiAlias(true);
            auto constraint = SkCanvas::kFast_SrcRectConstraint;
            if (analysis & BoundsAnalysis::kRequiresShaderTiling) {
                constraint = SkCanvas::kStrict_SrcRectConstraint;
                ctx.markShaderBasedTilingRequired(SkTileMode::kClamp);
            }
            device->drawSpecial(fImage.get(), netTransform, sampling, paint, constraint);
        }
    }
    if (preserveDeviceState && (analysis & BoundsAnalysis::kRequiresLayerCrop)) device->popClipStack();
}

sk_sp<SkShader> FilterResult::asShader(const Context& ctx, const SkSamplingOptions& xtraSampling,
                                       SkEnumBitMask<ShaderFlags> flags,
                                       const LayerSpace<SkIRect>& sampleBounds) const {
    if (!fImage) return nullptr;
    SkBlendMode cfMode;
    const bool cfIsSimple = !fColorFilter || (fColorFilter->asAColorMode(nullptr, &cfMode) &&
                                              cfMode <= SkBlendMode::kLastCoeffMode);
    auto meta = PACK_THIS_META();
    AsShaderPlan plan;
    skia_rs_if_plan_as_shader(&meta, to_samp(xtraSampling), static_cast<uint32_t>(flags.value()),
                              to_irect(SkIRect(sampleBounds)), cfIsSimple,
                              SkColorSpace::Equals(fImage->getColorSpace(), ctx.colorSpace()), &plan);
    if (plan.needsResolve) {
        FilterResult resolved = this->resolve(ctx, sampleBounds);
        return resolved ? resolved.getAnalyzedShaderView(ctx, plan.finalSampling,
                                                         resolved.analyzeBounds(sampleBounds, BoundsScope::kShaderOnly))
                        : nullptr;
    }
    return this->getAnalyzedShaderView(ctx, plan.finalSampling,
                                       SkEnumBitMask<BoundsAnalysis>(static_cast<BoundsAnalysis>(plan.analysis)));
}

sk_sp<SkShader> FilterResult::getAnalyzedShaderView(
        const Context& ctx, const SkSamplingOptions& finalSampling,
        SkEnumBitMask<BoundsAnalysis> analysis) const {
    auto meta = PACK_THIS_META();
    ShaderViewPlan plan;
    skia_rs_if_plan_shader_view(&meta, static_cast<uint32_t>(analysis.value()), &plan);
    SkTileMode effTile = static_cast<SkTileMode>(plan.effectiveTileMode);
    sk_sp<SkShader> shader = plan.usePixelOutset
            ? fImage->makePixelOutset(plan.outset)->asShader(SkTileMode::kClamp, finalSampling, plan.preDecal, plan.strict)
            : fImage->asShader(effTile, finalSampling, plan.preDecal, plan.strict);
    if (plan.strict) ctx.markShaderBasedTilingRequired(effTile);
    if (plan.requiresDecalInLayerSpace) {
        SkASSERT(fTileMode == SkTileMode::kDecal);
        SkRuntimeShaderBuilder builder(sk_ref_sp(GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kDecal)));
        builder.child("image") = std::move(shader);
        builder.uniform("decalBounds") = plan.decalBounds;
        shader = builder.makeShader();
        if (shader) shader = shader->makeWithLocalMatrix(plan.postDecal);
    }
    if (shader && fColorFilter) shader = shader->makeWithColorFilter(fColorFilter);
    return shader;
}

FilterResult FilterResult::rescale(const Context& ctx, const LayerSpace<SkSize>& scale,
                                   bool enforceDecal, bool allowOverscaling) const {
    const SkColorSpace* srcCS = (fImage && fImage->getColorSpace()) ? fImage->getColorSpace() : sk_srgb_singleton();
    const SkColorSpace* dstCS = ctx.colorSpace() ? ctx.colorSpace() : srcCS;
    auto meta = PACK_THIS_META();
    RescaleSetup setup;
    skia_rs_if_compute_rescale_setup(&meta, to_irect(SkIRect(ctx.desiredOutput())), to_size(SkSize(scale)),
                                     enforceDecal, allowOverscaling,
                                     fImage && fImage->colorType() == ctx.backend()->colorType(),
                                     SkColorSpace::Equals(srcCS, dstCS), &setup);
    if (setup.action == 0) return {};
    if (setup.action == 1) {
        FilterResult noop = *this;
        noop.fLayerBounds = LayerSpace<SkIRect>(setup.visibleLayerBounds);
        return noop;
    }
    if (setup.action == 2) {
        return this->subset(LayerSpace<SkIPoint>(setup.origin), LayerSpace<SkIRect>(setup.visibleLayerBounds));
    }

    LayerSpace<SkIRect> srcRect(setup.srcRect);
    SkTileMode tileMode = static_cast<SkTileMode>(setup.tileMode);
    bool cfBorder = setup.cfBorder, deferPeriodic = setup.deferPeriodicTiling;
    LayerSpace<SkRect> stepBoundsF{srcRect}, stepPixelBounds{srcRect};

    FilterResult image = *this;
    if (setup.preResolveDeferredXform) {
        image = image.resolve(ctx, srcRect);
        if (!image) return {};
        if (!cfBorder) image.fTileMode = tileMode;
    }
    if (deferPeriodic) image.fTileMode = SkTileMode::kClamp;

    int32_t xSteps = setup.xSteps, ySteps = setup.ySteps;
    do {
        RescaleStep step;
        skia_rs_if_compute_rescale_step(to_irect(SkIRect(srcRect)), to_rect(SkRect(stepBoundsF)),
                                        xSteps, ySteps, setup.finalScaleX, setup.finalScaleY,
                                        static_cast<int32_t>(tileMode), deferPeriodic, &step);
        xSteps = step.nextXSteps;
        ySteps = step.nextYSteps;

        LayerSpace<SkIRect> dstPixelBounds(step.dstPixelBounds);
        AutoSurface surface{ctx, dstPixelBounds, static_cast<PixelBoundary>(step.boundary), false};
        if (!surface) return {};
        auto analysis = image.analyzeBounds(step.scaleXform, step.sampleBounds, BoundsScope::kRescale);
        SkPaint paint;
        paint.setShader(image.getAnalyzedShaderView(ctx, image.sampling(), analysis));
#if !defined(SK_USE_SRCOVER_FOR_FILTERS)
        paint.setBlendMode(SkBlendMode::kSrc);
#endif
        surface->save();
        surface->concat(step.scaleXform);
        surface->drawRect(step.srcSampled, paint);
        surface->restore();
        if (cfBorder) {
            SkASSERT(fColorFilter && as_CFB(fColorFilter)->affectsTransparentBlack() && tileMode == SkTileMode::kClamp);
            draw_color_filtered_border(surface.canvas(), dstPixelBounds, fColorFilter);
            cfBorder = false;
        } else if (tileMode != SkTileMode::kDecal) {
            draw_tiled_border(surface.canvas(), tileMode, paint, LayerSpace<SkMatrix>(step.scaleXform),
                              stepPixelBounds, LayerSpace<SkRect>(dstPixelBounds));
        }
        image = surface.snap();
        image.fTileMode = deferPeriodic ? SkTileMode::kClamp : tileMode;
        stepBoundsF = LayerSpace<SkRect>(step.dstBoundsF);
        stepPixelBounds = LayerSpace<SkRect>(dstPixelBounds);
    } while (xSteps > 0 || ySteps > 0);

    if (deferPeriodic) image = image.insetByPixels(kLayerPadding);
    image.fTileMode = tileMode;
    image.fTransform.postConcat(LayerSpace<SkMatrix>::RectToRect(stepBoundsF, LayerSpace<SkRect>{srcRect}));
    image.fLayerBounds = LayerSpace<SkIRect>(setup.visibleLayerBounds);
    return image;
}

#undef PACK_THIS_META

FilterResult FilterResult::MakeFromPicture(const Context& ctx, sk_sp<SkPicture> pic,
                                           ParameterSpace<SkRect> cullRect) {
    SkASSERT(pic);
    LayerSpace<SkIRect> dstBounds = ctx.mapping().paramToLayer(cullRect).roundOut();
    if (!dstBounds.intersect(ctx.desiredOutput())) return {};
    SkSurfaceProps props = ctx.backend()->surfaceProps().cloneWithPixelGeometry(kUnknown_SkPixelGeometry);
    AutoSurface surface{ctx, dstBounds, PixelBoundary::kUnknown, true, &props};
    if (surface) {
        surface->clipRect(SkRect(cullRect));
        surface->drawPicture(std::move(pic));
    }
    return surface.snap();
}

FilterResult FilterResult::MakeFromShader(const Context& ctx, sk_sp<SkShader> shader, bool dither) {
    SkASSERT(shader);
    AutoSurface surface{ctx, ctx.desiredOutput(),
                        dither ? PixelBoundary::kUnknown : PixelBoundary::kTransparent, true};
    if (surface) {
        SkPaint paint;
        paint.setShader(shader);
        paint.setDither(dither);
#if !defined(SK_USE_SRCOVER_FOR_FILTERS)
        paint.setBlendMode(SkBlendMode::kSrc);
#endif
        surface->drawPaint(paint);
    }
    return surface.snap();
}

FilterResult FilterResult::MakeFromImage(const Context& ctx, sk_sp<SkImage> image, SkRect srcRect,
                                         ParameterSpace<SkRect> dstRect, const SkSamplingOptions& sampling) {
    SkASSERT(image);
    MakeFromImagePlan plan;
    skia_rs_if_plan_make_from_image(as_map(&ctx.mapping()), to_irect(SkIRect(ctx.desiredOutput())),
                                    to_isize(image->dimensions()), to_rect(srcRect),
                                    to_rect(SkRect(dstRect)), &plan);
    if (plan.action == 0) return {};
    if (plan.action == 1) {
        FilterResult subset{ctx.backend()->makeImage(plan.srcRectInt, std::move(image)),
                            LayerSpace<SkIPoint>(plan.srcRectInt.topLeft())};
        return subset.applyTransform(ctx, LayerSpace<SkMatrix>(plan.transform), sampling);
    }
    AutoSurface surface{ctx, LayerSpace<SkIRect>(plan.dstBounds), PixelBoundary::kTransparent, true};
    if (surface) {
        SkPaint paint;
        paint.setAntiAlias(true);
        surface->drawImageRect(std::move(image), plan.srcRect, plan.dstRect, sampling, &paint,
                               SkCanvas::kStrict_SrcRectConstraint);
    }
    return surface.snap();
}

// ============================================================================
// FilterResult::Builder
// ============================================================================

FilterResult::Builder::Builder(const Context& context) : fContext(context) {}
FilterResult::Builder::~Builder() = default;

SkSpan<sk_sp<SkShader>> FilterResult::Builder::createInputShaders(
        const LayerSpace<SkIRect>& outputBounds, bool evaluateInParameterSpace) {
    SkEnumBitMask<ShaderFlags> xtraFlags = ShaderFlags::kNone;
    SkMatrix layerToParam;
    if (evaluateInParameterSpace) {
        layerToParam = fContext.mapping().layerMatrix().asM33().invert().value_or(SkMatrix());
        if (!skia_rs_if_is_nearly_integer_translation(as_mat(&layerToParam), nullptr)) {
            xtraFlags |= ShaderFlags::kNonTrivialSampling;
        }
    }
    fInputShaders.reserve(fInputs.size());
    for (const auto& input : fInputs) {
        auto shader = input.fImage.asShader(fContext, input.fSampling, input.fFlags | xtraFlags,
                                            input.fSampleBounds.value_or(outputBounds));
        if (evaluateInParameterSpace && shader) shader = shader->makeWithLocalMatrix(layerToParam);
        fInputShaders.push_back(std::move(shader));
    }
    return SkSpan<sk_sp<SkShader>>(fInputShaders);
}

LayerSpace<SkIRect> FilterResult::Builder::outputBounds(
        std::optional<LayerSpace<SkIRect>> explicitOutput) const {
    LayerSpace<SkIRect> output = fContext.desiredOutput();
    if (explicitOutput && !output.intersect(*explicitOutput)) return LayerSpace<SkIRect>::Empty();
    return output;
}

FilterResult FilterResult::Builder::drawShader(sk_sp<SkShader> shader,
                                               const LayerSpace<SkIRect>& outputBounds,
                                               bool evaluateInParameterSpace) const {
    SkASSERT(!outputBounds.isEmpty());
    if (!shader) return {};
    AutoSurface surface{fContext, outputBounds, PixelBoundary::kTransparent, evaluateInParameterSpace};
    if (surface) {
        SkPaint paint;
        paint.setShader(std::move(shader));
#if !defined(SK_USE_SRCOVER_FOR_FILTERS)
        paint.setBlendMode(SkBlendMode::kSrc);
#endif
        surface->drawPaint(paint);
    }
    return surface.snap();
}

FilterResult FilterResult::Builder::merge() {
    SkASSERT(!fInputs.empty());
    if (fInputs.size() == 1) {
        SkASSERT(!fInputs[0].fSampleBounds.has_value() && fInputs[0].fSampling == kDefaultSampling &&
                 fInputs[0].fFlags == ShaderFlags::kNone);
        return fInputs[0].fImage;
    }
    const auto merged = LayerSpace<SkIRect>::Union((int)fInputs.size(),
                                                   [this](int i) { return fInputs[i].fImage.layerBounds(); });
    AutoSurface surface{fContext, this->outputBounds(merged), PixelBoundary::kTransparent, false};
    if (surface) {
        for (const auto& input : fInputs) {
            SkASSERT(!input.fSampleBounds.has_value() && input.fSampling == kDefaultSampling &&
                     input.fFlags == ShaderFlags::kNone);
            input.fImage.draw(fContext, surface.device(), true);
        }
    }
    return surface.snap();
}

FilterResult FilterResult::Builder::blur(const LayerSpace<SkSize>& sigma) {
    SkASSERT(fInputs.size() == 1);
    const SkBlurEngine* engine = fContext.backend()->getBlurEngine();
    SkASSERT(engine);
    const auto* algorithm = engine->findAlgorithm(SkSize(sigma), fContext.backend()->colorType());
    if (!algorithm) return {};

    BlurPlan plan;
    skia_rs_if_plan_builder_blur(to_irect(SkIRect(fContext.desiredOutput())),
                                 to_irect(SkIRect(fInputs[0].fImage.layerBounds())),
                                 to_size(SkSize(sigma)), algorithm->maxSigma(), &plan);
    if (!plan.valid) return {};

    LayerSpace<SkIRect> outputBounds(plan.outputBounds);
    FilterResult lowRes = fInputs[0].fImage.rescale(
            fContext.withNewDesiredOutput(LayerSpace<SkIRect>(plan.sampleBounds)),
            LayerSpace<SkSize>(plan.rescaleScale), algorithm->supportsOnlyDecalTiling(), true);
    if (!lowRes) return {};

    SkMatrix lowResXform = SkMatrix(lowRes.fTransform);
    LowResBlurPlan lrPlan;
    skia_rs_if_plan_low_res_blur(to_size(SkSize(sigma)), algorithm->maxSigma(),
                                 algorithm->supportsOnlyDecalTiling(), to_irect(SkIRect(outputBounds)),
                                 to_isize(lowRes.fImage->dimensions()), as_mat(&lowResXform),
                                 static_cast<int32_t>(lowRes.tileMode()),
                                 static_cast<int32_t>(lowRes.fBoundary), &lrPlan);
    if (!lrPlan.valid) return {};

    sk_sp<SkSpecialImage> lowResBlur = lowRes.refImage();
    if (lrPlan.outsetSourceImage) lowResBlur = lowResBlur->makePixelOutset(kLayerPadding);
    lowResBlur = algorithm->blur(lrPlan.lowResSigma, lowResBlur, SkIRect::MakeSize(lowResBlur->dimensions()),
                                 static_cast<SkTileMode>(lrPlan.tileMode), lrPlan.blurOutputBounds);
    if (!lowResBlur) return {};

    FilterResult result{std::move(lowResBlur), LayerSpace<SkIRect>(lrPlan.srcRelativeOutput).topLeft()};
    if (lowRes.tileMode() == SkTileMode::kClamp || lowRes.tileMode() == SkTileMode::kDecal) {
        result = result.insetByPixels(kLayerPadding);
    }
    result.fTransform.postConcat(lowRes.fTransform);
    if (lowRes.tileMode() == SkTileMode::kDecal) {
        outputBounds = this->outputBounds(result.fTransform.mapRect(LayerSpace<SkIRect>(result.fImage->dimensions())));
    }
    result.fLayerBounds = outputBounds;
    result.fTileMode = lowRes.tileMode();
    return result;
}

}  // namespace skif
