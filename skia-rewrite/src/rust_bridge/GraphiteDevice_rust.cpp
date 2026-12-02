/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.24 (`skia-rs-graphite-device`),
// covering:
//   - src/gpu/graphite/Device.cpp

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
#include <functional>
#include <optional>
#include <string>
#include <tuple>
#include <unordered_map>
#include <vector>

using RescaleGamma       = SkImage::RescaleGamma;
using RescaleMode        = SkImage::RescaleMode;
using ReadPixelsCallback = SkImage::ReadPixelsCallback;
using ReadPixelsContext  = SkImage::ReadPixelsContext;

#if defined(GPU_TEST_UTILS)
int gOverrideMaxTextureSizeGraphite = 0;
std::atomic<int> gNumTilesDrawnGraphite{0};
#endif

namespace {

struct RsRect {
    float left;
    float top;
    float right;
    float bottom;
};

struct RsGraphiteRect {
    float vals[4];
};

struct RsTransform {
    float m[16];
    float inv_m[16];
    uint32_t typ;
    float min_scale_factor;
    float max_scale_factor;
};

struct RsSnapRectResult {
    RsGraphiteRect rect;
    float stroke_width;
};

struct RsSnapSrcDstResult {
    RsRect src_rect;
    RsRect dst_rect;
};

struct RsDRRectDecision {
    uint8_t kind;
    uint8_t join;
    RsRect rect;
    float radii[4][2];
    float stroke_width;
};

struct RsClampImageSetResult {
    RsRect clamped_src;
    RsRect clamped_dst;
    float local_matrix_9[9];
};

struct RsSafeIntersectionTreeSet;

extern "C" {
bool skia_rs_graphite_device_strategy_requires_msaa_target(uint8_t strategy);
RsSnapRectResult skia_rs_graphite_device_snap_rect_to_pixels(
        const RsTransform* local_to_device,
        RsGraphiteRect rect,
        bool has_stroke_width,
        float stroke_width);
RsSnapSrcDstResult skia_rs_graphite_device_snap_src_and_dst_rect_to_pixels(
        const RsTransform* local_to_device,
        RsRect src_rect,
        RsRect dst_rect);
RsGraphiteRect skia_rs_graphite_device_compute_inner_fill_bounds(
        RsGraphiteRect candidate_rect,
        const RsTransform* local_to_device);
bool skia_rs_graphite_device_is_pixel_aligned(RsGraphiteRect r, const RsTransform* t);
bool skia_rs_graphite_device_is_simple_shape(bool is_flood_fill,
                                             bool is_inverted,
                                             bool is_rect,
                                             bool is_rrect,
                                             bool is_line,
                                             bool rrect_all_corners_circular,
                                             int32_t style);
bool skia_rs_graphite_device_is_arc_oval_fast_path(bool has_path_effect,
                                                   float sweep_angle,
                                                   bool is_fill_style,
                                                   bool is_stroke_style,
                                                   uint8_t cap,
                                                   bool is_wedge);
RsDRRectDecision skia_rs_graphite_device_analyze_drrect(RsRect outer_rect,
                                                        bool outer_is_rect,
                                                        const float (*outer_radii)[2],
                                                        RsRect inner_rect,
                                                        bool inner_is_rect,
                                                        const float (*inner_radii)[2],
                                                        const RsTransform* local_to_device);
uint8_t skia_rs_graphite_device_choose_msaa_renderer(int32_t style,
                                                     bool is_convex,
                                                     bool is_inverted,
                                                     bool is_path,
                                                     int32_t path_verb_count,
                                                     RsGraphiteRect draw_bounds);
bool skia_rs_graphite_device_can_use_circular_arc_renderer(float sweep_angle,
                                                           float oval_w,
                                                           float oval_h,
                                                           bool is_wedge,
                                                           const RsTransform* local_to_device,
                                                           RsGraphiteRect draw_bounds,
                                                           int32_t style,
                                                           uint8_t cap);
uint8_t skia_rs_graphite_device_choose_edge_aa_quad_renderer(
        bool is_rect,
        uint8_t edge_flags,
        RsGraphiteRect quad_bounds,
        const RsTransform* local_to_device);
uint8_t skia_rs_graphite_device_choose_path_strategy_renderer(
        uint8_t strategy,
        bool compute_atlas_suitable,
        int32_t atlased_path_count,
        float min_path_size_for_msaa,
        RsGraphiteRect draw_bounds,
        bool sparse_strips_enabled,
        int32_t style,
        bool is_convex,
        bool is_inverted,
        bool is_path,
        int32_t path_verb_count);
bool skia_rs_graphite_device_needs_flush_before_draw(int32_t pending_render_steps,
                                                     int32_t num_new_render_steps,
                                                     int32_t clip_elements_to_record,
                                                     uint8_t dst_read_strategy);
bool skia_rs_graphite_device_exceeds_single_pass_render_steps(int32_t num_new_render_steps,
                                                              int32_t effective_clip_count);
RsClampImageSetResult skia_rs_graphite_device_clamp_image_set_src_dst(RsRect image_bounds,
                                                                      RsRect src_rect,
                                                                      RsRect dst_rect);
RsSafeIntersectionTreeSet* skia_rs_graphite_device_intersection_tree_set_new();
void skia_rs_graphite_device_intersection_tree_set_free(RsSafeIntersectionTreeSet* ptr);
uint16_t skia_rs_graphite_device_intersection_tree_set_add(RsSafeIntersectionTreeSet* ptr,
                                                           uint16_t draw_order,
                                                           RsGraphiteRect rect);
void skia_rs_graphite_device_intersection_tree_set_reset(RsSafeIntersectionTreeSet* ptr);
size_t skia_rs_graphite_device_chained_label(const uint8_t* base_ptr,
                                             size_t base_len,
                                             const char* for_empty,
                                             const char* for_concat,
                                             uint8_t* out_buf,
                                             size_t out_cap);
}

inline RsGraphiteRect to_rs_grect(const skgpu::graphite::Rect& r) {
    RsGraphiteRect out;
    r.vals().store(out.vals);
    return out;
}

inline skgpu::graphite::Rect from_rs_grect(RsGraphiteRect r) {
    return skgpu::graphite::Rect::FromVals(skvx::float4::Load(r.vals));
}

inline RsRect to_rs_rect(SkRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkRect from_rs_rect(RsRect r) { return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }

inline RsTransform to_rs_transform(const skgpu::graphite::Transform& t) {
    RsTransform out;
    t.matrix().getColMajor(out.m);
    t.inverse().getColMajor(out.inv_m);
    out.typ = static_cast<uint32_t>(t.type());
    if (t.type() < skgpu::graphite::Transform::Type::kPerspective) {
        auto sf = t.scaleFactors({0.f, 0.f});
        out.min_scale_factor = sf.first;
        out.max_scale_factor = sf.second;
    } else {
        out.min_scale_factor = 1.f;
        out.max_scale_factor = 1.f;
    }
    return out;
}

std::string rust_chained_label(std::string_view base, const char* forEmpty, const char* forConcat) {
    char buf[256];
    size_t len = skia_rs_graphite_device_chained_label(
            reinterpret_cast<const uint8_t*>(base.data()),
            base.size(),
            forEmpty,
            forConcat,
            reinterpret_cast<uint8_t*>(buf),
            sizeof(buf));
    if (len <= sizeof(buf)) {
        return std::string(buf, len);
    }
    std::string out(len, '\0');
    skia_rs_graphite_device_chained_label(
            reinterpret_cast<const uint8_t*>(base.data()),
            base.size(),
            forEmpty,
            forConcat,
            reinterpret_cast<uint8_t*>(out.data()),
            out.size());
    return out;
}

}  // namespace

namespace skgpu::graphite {

class Recording;
enum class TextureFormat : uint8_t;

#define ASSERT_SINGLE_OWNER SkASSERT(fRecorder); SKGPU_ASSERT_SINGLE_OWNER(fRecorder->singleOwner())

namespace {

const SkStrokeRec& DefaultFillStyle() {
    static const SkStrokeRec kFillStyle(SkStrokeRec::kFill_InitStyle);
    return kFillStyle;
}

std::optional<SkColor4f> extract_paint_color(const PaintParams& paint,
                                             const SkColorInfo& dstColorInfo) {
    SkASSERT(paint.finalBlendMode() == SkBlendMode::kSrc ||
             paint.finalBlendMode() == SkBlendMode::kSrcOver);
    if (paint.shader() || paint.imageShader() || paint.colorFilter()) {
        return std::nullopt;
    }
    return PaintParams::Color4fPrepForDst(paint.color(), dstColorInfo);
}

Rect snap_rect_to_pixels(const Transform& localToDevice,
                         const Rect& rect,
                         float* strokeWidth = nullptr) {
    RsTransform t = to_rs_transform(localToDevice);
    RsSnapRectResult res = skia_rs_graphite_device_snap_rect_to_pixels(
            &t, to_rs_grect(rect), strokeWidth != nullptr, strokeWidth ? *strokeWidth : 0.f);
    if (strokeWidth) {
        *strokeWidth = res.stroke_width;
    }
    return from_rs_grect(res.rect);
}

void snap_src_and_dst_rect_to_pixels(const Transform& localToDevice,
                                     SkRect* srcRect,
                                     SkRect* dstRect) {
    RsTransform t = to_rs_transform(localToDevice);
    RsSnapSrcDstResult res = skia_rs_graphite_device_snap_src_and_dst_rect_to_pixels(
            &t, to_rs_rect(*srcRect), to_rs_rect(*dstRect));
    *srcRect = from_rs_rect(res.src_rect);
    *dstRect = from_rs_rect(res.dst_rect);
}

Rect get_inner_bounds(const Geometry& geometry, const Transform& localToDevice) {
    auto applyAAInset = [&](Rect rect) {
        RsTransform t = to_rs_transform(localToDevice);
        return from_rs_grect(
                skia_rs_graphite_device_compute_inner_fill_bounds(to_rs_grect(rect), &t));
    };

    if (geometry.isEdgeAAQuad()) {
        const EdgeAAQuad& quad = geometry.edgeAAQuad();
        if (quad.isRect()) {
            return applyAAInset(quad.bounds());
        }
    } else if (geometry.isShape()) {
        const Shape& shape = geometry.shape();
        if (shape.isRect()) {
            return applyAAInset(shape.rect());
        } else if (shape.isRRect()) {
            return applyAAInset(SkRRectPriv::InnerBounds(shape.rrect()));
        }
    }

    return Rect::InfiniteInverted();
}

SkIRect rect_to_pixelbounds(const Rect& r) {
    return r.makeRoundOut().asSkIRect();
}

bool is_pixel_aligned(const Rect& r, const Transform& t) {
    RsTransform rt = to_rs_transform(t);
    return skia_rs_graphite_device_is_pixel_aligned(to_rs_grect(r), &rt);
}

bool is_simple_shape(const Shape& shape, const Transform& localToDevice, SkStrokeRec::Style type) {
    bool allCircular = false;
    if (shape.isRRect() && type == SkStrokeRec::kStroke_Style) {
        const float tol =
                localToDevice.localAARadius(shape.bounds()) * Shape::kDefaultPixelTolerance;
        allCircular = SkRRectPriv::AllCornersRelativelyCircular(shape.rrect(), tol);
    }
    return skia_rs_graphite_device_is_simple_shape(
            shape.isFloodFill(),
            shape.inverted(),
            shape.isRect(),
            shape.isRRect(),
            shape.isLine(),
            allCircular,
            static_cast<int32_t>(type));
}

class ScopedDrawBuilder {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    explicit ScopedDrawBuilder(Recorder* recorder)
            : fRecorder(recorder),
              fKeyAndDataBuilder(fRecorder->priv().popOrCreateKeyAndDataBuilder()) {
        SkASSERT(fKeyAndDataBuilder);
        SkDEBUGCODE(this->gatherer()->checkReset();)
        SkDEBUGCODE(this->builder()->checkReset();)
    }

    ~ScopedDrawBuilder() {
        SkASSERT(fKeyAndDataBuilder && fRecorder);
        this->gatherer()->resetForDraw();
        this->builder()->resetForDraw();
        fRecorder->priv().pushKeyAndDataBuilder(std::move(fKeyAndDataBuilder));
    }

    PipelineDataGatherer* gatherer() { return &fKeyAndDataBuilder->first; }
    PaintParamsKeyBuilder* builder() { return &fKeyAndDataBuilder->second; }

    ScopedDrawBuilder(const ScopedDrawBuilder&) = delete;
    ScopedDrawBuilder& operator=(const ScopedDrawBuilder&) = delete;

private:
    Recorder* fRecorder;
    std::unique_ptr<KeyAndDataBuilder> fKeyAndDataBuilder;
};

}  // anonymous namespace

class Device::IntersectionTreeSet {
public:
    IntersectionTreeSet() : fHandle(skia_rs_graphite_device_intersection_tree_set_new()) {}
    ~IntersectionTreeSet() {
        skia_rs_graphite_device_intersection_tree_set_free(fHandle);
    }

    DisjointStencilIndex add(CompressedPaintersOrder drawOrder, Rect rect) {
        uint16_t stencilBits = skia_rs_graphite_device_intersection_tree_set_add(
                fHandle, drawOrder.bits(), to_rs_grect(rect));
        static_assert(sizeof(DisjointStencilIndex) == sizeof(uint16_t));
        DisjointStencilIndex stencil = std::bit_cast<DisjointStencilIndex>(stencilBits);
        SkASSERT(stencil != DrawOrder::kUnassigned);
        return stencil;
    }

    void reset() {
        skia_rs_graphite_device_intersection_tree_set_reset(fHandle);
    }

private:
    RsSafeIntersectionTreeSet* fHandle;
};

sk_sp<Device> Device::Make(Recorder* recorder,
                           const SkImageInfo& ii,
                           skgpu::Budgeted budgeted,
                           Mipmapped mipmapped,
                           SkBackingFit backingFit,
                           const SkSurfaceProps& props,
                           LoadOp initialLoadOp,
                           std::string_view label,
                           bool registerWithRecorder,
                           bool allowUnpremul) {
    SkASSERT(!(mipmapped == Mipmapped::kYes && backingFit == SkBackingFit::kApprox));
    if (!recorder) {
        return nullptr;
    }

    const Caps* caps = recorder->priv().caps();
    SkISize backingDimensions = backingFit == SkBackingFit::kApprox ? GetApproxSize(ii.dimensions())
                                                                    : ii.dimensions();
    auto textureInfo = caps->getDefaultSampledTextureInfo(ii.colorType(),
                                                          mipmapped,
                                                          recorder->priv().isProtected(),
                                                          Renderable::kYes);

    return Make(recorder,
                TextureProxy::Make(caps, recorder->priv().resourceProvider(),
                                   backingDimensions, textureInfo, budgeted, label),
                ii.dimensions(),
                ii.colorInfo(),
                props,
                initialLoadOp,
                registerWithRecorder,
                allowUnpremul);
}

sk_sp<Device> Device::Make(Recorder* recorder,
                           sk_sp<TextureProxy> target,
                           SkISize deviceSize,
                           const SkColorInfo& colorInfo,
                           const SkSurfaceProps& props,
                           LoadOp initialLoadOp,
                           bool registerWithRecorder,
                           bool allowUnpremul) {
    if (!recorder || !target) {
        return nullptr;
    }

    const Caps* caps = recorder->priv().caps();
    PathRendererStrategy strategy = recorder->priv().rendererProvider()->pathRendererStrategy();
    if (skia_rs_graphite_device_strategy_requires_msaa_target(static_cast<uint8_t>(strategy))) {
        if (caps->getCompatibleMSAASampleCount(target->textureInfo()) <= SampleCount::k1) {
            return nullptr;
        }
    }

    sk_sp<DrawContext> dc = DrawContext::Make(recorder->priv().caps(),
                                              std::move(target),
                                              deviceSize,
                                              colorInfo,
                                              props,
                                              allowUnpremul);
    if (!dc) {
        return nullptr;
    } else if (initialLoadOp == LoadOp::kClear) {
        dc->clear(SkColors::kTransparent);
    } else if (initialLoadOp == LoadOp::kDiscard) {
        dc->discard();
    }

    sk_sp<Device> device{new Device(recorder, std::move(dc))};
    if (registerWithRecorder) {
        recorder->registerDevice(device);
    } else {
        SkDEBUGCODE(device->fScopedRecordingID = recorder->priv().nextRecordingID();)
    }
    return device;
}

static constexpr int kGridCellSize = 16;
static constexpr int kMaxBruteForceN = 64;
static constexpr int kMaxGridSize = 32;

Device::Device(Recorder* recorder, sk_sp<DrawContext> dc)
        : SkDevice(dc->imageInfo(), dc->surfaceProps())
        , fRecorder(recorder)
        , fDC(std::move(dc))
        , fClip(this)
        , fColorDepthBoundsManager(std::make_unique<HybridBoundsManager>(
                  fDC->imageInfo().dimensions(), kGridCellSize, kMaxBruteForceN, kMaxGridSize))
        , fDisjointStencilSet(std::make_unique<IntersectionTreeSet>())
        , fCachedLocalToDevice(SkM44())
        , fCurrentDepth(DrawOrder::kClearDepth)
        , fSubRunControl(recorder->priv().caps()->getSubRunControl(
                fDC->surfaceProps().isUseDeviceIndependentFonts())) {
    SkASSERT(SkToBool(fDC) && SkToBool(fRecorder));
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (recorder->priv().rendererProvider()->pathRendererStrategy() ==
        PathRendererStrategy::kCPUSparseStripsMSAA8) {
        fStripGenerator = std::make_unique<StripGenerator>(
                this->width(),
                this->height(),
                recorder->priv().sharedContext()->globalCache()->getLUTArray(),
                recorder);
    }
#endif
}

Device::~Device() {
    SkASSERT(!fRecorder || fScopedRecordingID != 0);
#if defined(SK_DEBUG)
    if (fScopedRecordingID != 0 && fRecorder) {
        SkASSERT(fScopedRecordingID == fRecorder->priv().nextRecordingID());
    }
#endif
}

#if defined(GPU_TEST_UTILS)
int Device::testingOnly_pendingRenderSteps() const {
    return fDC->pendingRenderSteps();
}
#endif

void Device::setImmutable() {
    if (fRecorder) {
        this->flushPendingWork(/*drawContext=*/nullptr);
        fRecorder->deregisterDevice(this);
        this->abandonRecorder();
        this->resetStorageCache();
    }
}

bool Device::notifyInUse(Recorder* recorder, DrawContext* drawContext) {
    if (this->isScratchDevice()) {
        if (fLastTask) {
            if (drawContext) {
                drawContext->stageScratchReadDependency(fDC->target().refProxy(), fLastTask);
            } else {
                recorder->priv().addPendingRead(fDC->target().proxy());
                recorder->priv().add(fLastTask);
            }
        } else {
            SkASSERT(!fRecorder || fRecorder == recorder);
        }
        return false;
    } else {
        if (fRecorder == recorder) {
            this->flushPendingWork(/*drawContext=*/nullptr);
            if (drawContext) {
                fMustFlushDependencies = true;
            }
        }
        return !SkToBool(fRecorder) || this->unique();
    }
}

bool Device::hasPendingReads(const TextureProxy* texture) const {
    return fRecorder && fDC->readsTexture(texture);
}

const Transform& Device::localToDeviceTransform() {
    if (this->checkLocalToDeviceDirty()) {
        fCachedLocalToDevice = Transform{this->localToDevice44()};
    }
    return fCachedLocalToDevice;
}

SkStrikeDeviceInfo Device::strikeDeviceInfo() const {
    return {this->surfaceProps(), this->scalerContextFlags(), &fSubRunControl};
}

sk_sp<SkDevice> Device::createDevice(const CreateInfo& info, const SkPaint*) {
    SkSurfaceProps props =
            this->surfaceProps().cloneWithPixelGeometry(info.fPixelGeometry);
    LoadOp initialLoadOp = info.fInfo.isOpaque() ? LoadOp::kDiscard : LoadOp::kClear;

    std::string label = rust_chained_label(
            fDC->target().proxy()->label(), "ChildDevice", "_ChildDevice");

    return Make(fRecorder,
                info.fInfo,
                skgpu::Budgeted::kYes,
                Mipmapped::kNo,
                SkBackingFit::kApprox,
                props,
                initialLoadOp,
                label);
}

sk_sp<SkSurface> Device::makeSurface(const SkImageInfo& ii, const SkSurfaceProps& props) {
    return SkSurfaces::RenderTarget(fRecorder, ii, Mipmapped::kNo, &props);
}

sk_sp<Image> Device::makeImageCopy(const SkIRect& subset,
                                   Budgeted budgeted,
                                   Mipmapped mipmapped,
                                   SkBackingFit backingFit) {
    ASSERT_SINGLE_OWNER

    this->flushPendingWork(/*drawContext=*/nullptr);

    std::string label = rust_chained_label(
            fDC->target().proxy()->label(), "CopyDeviceTexture", "_DeviceCopy");

    return Image::Copy(fRecorder,
                       /*drawContext=*/nullptr,
                       fDC->target(),
                       this->imageInfo().colorInfo(),
                       subset,
                       budgeted,
                       mipmapped,
                       backingFit,
                       label);
}

bool Device::onReadPixels(const SkPixmap& pm, int srcX, int srcY) {
#if defined(GPU_TEST_UTILS)
    ASSERT_SINGLE_OWNER
    if (Context* context = fRecorder->priv().context()) {
        std::unique_ptr<Recording> recording = fRecorder->snap();
        if (!recording) {
            return false;
        }
        InsertRecordingInfo info;
        info.fRecording = recording.get();
        if (!context->insertRecording(info)) {
            return false;
        }
        return context->priv().readPixels(pm, fDC->target(), this->imageInfo(), srcX, srcY);
    }
#endif
    return false;
}

bool Device::onWritePixels(const SkPixmap& src, int x, int y) {
    ASSERT_SINGLE_OWNER

    const TextureProxy* target = fDC->target().proxy();
    if (!fRecorder->priv().caps()->isCopyableDst(target->textureInfo())) {
        auto image = SkImages::RasterFromPixmap(src, nullptr, nullptr);
        image = SkImages::TextureFromImage(fRecorder, image.get());
        if (!image) {
            return false;
        }

        SkPaint paint;
        paint.setBlendMode(SkBlendMode::kSrc);
        this->drawImageRect(image.get(),
                            /*src=*/nullptr,
                            SkRect::MakeXYWH(x, y, src.width(), src.height()),
                            SkFilterMode::kNearest,
                            paint,
                            SkCanvas::kFast_SrcRectConstraint);
        return true;
    }

    SkASSERT(fDC->target().origin() == Origin::kTopLeft);

    SkIRect dstRect = SkIRect::MakePtSize({x, y}, src.dimensions());
    if (!target->isFullyLazy() && !dstRect.intersect(SkIRect::MakeSize(target->dimensions()))) {
        return false;
    }

    MipLevel level{src.addr(dstRect.fLeft - x, dstRect.fTop - y), src.rowBytes()};

    this->internalFlush();
    const UploadSource uploadSource = UploadSource::Make(fRecorder->priv().caps(),
                                                         fDC->target(),
                                                         src.info().colorInfo(),
                                                         this->imageInfo().colorInfo(),
                                                         SkSpan(&level, 1),
                                                         dstRect);
    return fDC->recordUpload(fRecorder, uploadSource);
}

bool Device::isClipAntiAliased() const {
    ClipStack::ClipState type = fClip.clipState();
    if (type == ClipStack::ClipState::kWideOpen || type == ClipStack::ClipState::kEmpty) {
        return false;
    } else if (type == ClipStack::ClipState::kDeviceRect) {
        const ClipStack::Element rect = *fClip.begin();
        SkASSERT(rect.fShape.isRect() && rect.fLocalToDevice.type() == Transform::Type::kIdentity);
        return rect.fShape.rect() != rect.fShape.rect().makeRoundOut();
    } else {
        return true;
    }
}

SkIRect Device::devClipBounds() const {
    return rect_to_pixelbounds(fClip.conservativeBounds());
}

void Device::android_utils_clipAsRgn(SkRegion* region) const {
    SkIRect bounds = this->devClipBounds();
    region->setRect(bounds);
    const SkRegion deviceBounds(bounds);
    for (const ClipStack::Element& e : fClip) {
        SkRegion tmp;
        if (e.fShape.isRect() && e.fLocalToDevice.type() == Transform::Type::kIdentity) {
            tmp.setRect(rect_to_pixelbounds(e.fShape.rect()));
        } else {
            SkPath tmpPath = e.fShape.asPath().makeTransform(e.fLocalToDevice);
            tmp.setPath(tmpPath, deviceBounds);
        }

        region->op(tmp, (SkRegion::Op) e.fOp);
    }
}

void Device::clipRect(const SkRect& rect, SkClipOp op, bool aa) {
    SkASSERT(op == SkClipOp::kIntersect || op == SkClipOp::kDifference);
    auto snapping = aa ? ClipStack::PixelSnapping::kNo : ClipStack::PixelSnapping::kYes;
    fClip.clipShape(this->localToDeviceTransform(), Shape{rect}, op, snapping);
}

void Device::clipRRect(const SkRRect& rrect, SkClipOp op, bool aa) {
    SkASSERT(op == SkClipOp::kIntersect || op == SkClipOp::kDifference);
    auto snapping = aa ? ClipStack::PixelSnapping::kNo : ClipStack::PixelSnapping::kYes;
    fClip.clipShape(this->localToDeviceTransform(), Shape{rrect}, op, snapping);
}

void Device::clipPath(const SkPath& path, SkClipOp op, bool aa) {
    SkASSERT(op == SkClipOp::kIntersect || op == SkClipOp::kDifference);
    fClip.clipShape(this->localToDeviceTransform(), Shape{path}, op);
}

void Device::onClipShader(sk_sp<SkShader> shader) {
    fClip.clipShader(std::move(shader));
}

void Device::clipRegion(const SkRegion& globalRgn, SkClipOp op) {
    SkASSERT(op == SkClipOp::kIntersect || op == SkClipOp::kDifference);

    Transform globalToDevice{this->globalToDevice()};

    if (globalRgn.isEmpty()) {
        fClip.clipShape(globalToDevice, Shape{}, op);
    } else if (globalRgn.isRect()) {
        fClip.clipShape(globalToDevice, Shape{SkRect::Make(globalRgn.getBounds())}, op,
                        ClipStack::PixelSnapping::kYes);
    } else {
        SkPath path = globalRgn.getBoundaryPath();
        fClip.clipShape(globalToDevice, Shape{path}, op);
    }
}

void Device::replaceClip(const SkIRect& rect) {}

void Device::drawPaint(const SkPaint& paint) {
    ASSERT_SINGLE_OWNER

    Shape inverseFill;
    inverseFill.setInverted(true);
    SkASSERT(inverseFill.isFloodFill());

    this->drawGeometry(this->localToDeviceTransform(),
                       Geometry(inverseFill),
                       PaintParams(paint),
                       DefaultFillStyle());
}

void Device::drawRect(const SkRect& r, const SkPaint& paint) {
    Rect rectToDraw(r);
    SkStrokeRec style(paint);
    if (!paint.isAntiAlias()) {
        if (style.isFillStyle()) {
            rectToDraw = snap_rect_to_pixels(this->localToDeviceTransform(), rectToDraw);
        } else {
            const bool strokeAndFill = style.getStyle() == SkStrokeRec::kStrokeAndFill_Style;
            float strokeWidth = style.getWidth();
            rectToDraw = snap_rect_to_pixels(this->localToDeviceTransform(),
                                             rectToDraw, &strokeWidth);
            style.setStrokeStyle(strokeWidth, strokeAndFill);
        }
    }
    this->drawGeometryWithPathEffect(this->localToDeviceTransform(),
                                     Geometry(Shape(rectToDraw)),
                                     PaintParams(paint),
                                     style,
                                     paint.getPathEffect());
}

void Device::drawVertices(const SkVertices* vertices, sk_sp<SkBlender> blender,
                          const SkPaint& paint, bool skipColorXform) {
    const SkBlender* primitiveBlender =
            !vertices->priv().hasColors() ? nullptr :
                                  blender ? blender.get()
                                          : GetBlendModeSingleton(SkBlendMode::kSrcOver);
    this->drawGeometry(this->localToDeviceTransform(),
                       Geometry(sk_ref_sp(vertices)),
                       PaintParams(paint, primitiveBlender, skipColorXform),
                       DefaultFillStyle());
}

bool Device::drawAsTiledImageRect(SkCanvas* canvas,
                                  const SkImage* image,
                                  const SkRect* src,
                                  const SkRect& dst,
                                  const SkSamplingOptions& sampling,
                                  const SkPaint& paint,
                                  SkCanvas::SrcRectConstraint constraint) {
    auto recorder = canvas->recorder();
    if (!recorder) {
        return false;
    }
    SkASSERT(src);

    size_t cacheSize = recorder->priv().getResourceCacheLimit();
    size_t maxTextureSize = recorder->priv().caps()->maxTextureSize();

#if defined(GPU_TEST_UTILS)
    if (gOverrideMaxTextureSizeGraphite) {
        maxTextureSize = gOverrideMaxTextureSizeGraphite;
    }
    gNumTilesDrawnGraphite.store(0, std::memory_order_relaxed);
#endif

    SkRect finalSrc = *src;
    SkRect finalDst = dst;
    if (!paint.isAntiAlias()) {
        snap_src_and_dst_rect_to_pixels(this->localToDeviceTransform(),
                                        &finalSrc, &finalDst);
    }

    [[maybe_unused]] auto [wasTiled, numTiles] =
            skgpu::TiledTextureUtils::DrawAsTiledImageRect(canvas,
                                                           image,
                                                           finalSrc,
                                                           finalDst,
                                                           SkCanvas::kAll_QuadAAFlags,
                                                           sampling,
                                                           &paint,
                                                           constraint,
                                                           /* sharpenMM= */ true,
                                                           cacheSize,
                                                           maxTextureSize);
#if defined(GPU_TEST_UTILS)
    gNumTilesDrawnGraphite.store(numTiles, std::memory_order_relaxed);
#endif
    return wasTiled;
}

void Device::drawMesh(const SkMesh& mesh, sk_sp<SkBlender> blender, const SkPaint& paint) {
    if (!mesh.isValid()) {
        return;
    }

    sk_sp<SkMesh::VertexBuffer> vb = mesh.refVertexBuffer();
    sk_sp<SkMesh::IndexBuffer> ib = mesh.refIndexBuffer();
    size_t vertexOffset = mesh.vertexOffset();
    size_t indexOffset = mesh.indexOffset();

    SkASSERTF(vb, "Vertex buffer should always exist for a valid SkMesh.");
    if (auto* privVB = static_cast<SkMeshPriv::VB*>(vb.get()); privVB && privVB->peek()) {
        auto data = SkTAddOffset<const void>(privVB->peek(), vertexOffset);
        size_t size = mesh.vertexCount() * mesh.spec()->stride();
        vb = SkMeshPriv::CpuVertexBuffer::Make(data, size);
        vertexOffset = 0;
    }
    if (ib) {
        if (auto* privIB = static_cast<SkMeshPriv::IB*>(ib.get()); privIB && privIB->peek()) {
            auto data = SkTAddOffset<const void>(privIB->peek(), indexOffset);
            size_t size = mesh.indexCount() * sizeof(uint16_t);
            ib = SkMeshPriv::CpuIndexBuffer::Make(data, size);
            indexOffset = 0;
        }
    }

    SkMesh drawMesh;
    SkSpan<SkMesh::ChildPtr> children(const_cast<SkMesh::ChildPtr*>(mesh.children().data()),
                                      mesh.children().size());
    if (ib) {
        auto result = SkMesh::MakeIndexed(mesh.refSpec(),
                                          mesh.mode(),
                                          std::move(vb),
                                          mesh.vertexCount(),
                                          vertexOffset,
                                          std::move(ib),
                                          mesh.indexCount(),
                                          indexOffset,
                                          mesh.refUniforms(),
                                          children,
                                          mesh.bounds());
        SkASSERT(result.mesh.isValid());
        drawMesh = std::move(result.mesh);
    } else {
        auto result = SkMesh::Make(mesh.refSpec(),
                                   mesh.mode(),
                                   std::move(vb),
                                   mesh.vertexCount(),
                                   vertexOffset,
                                   mesh.refUniforms(),
                                   children,
                                   mesh.bounds());
        SkASSERT(result.mesh.isValid());
        drawMesh = std::move(result.mesh);
    }

    SkBlender* primitiveBlender =
        (blender && SkMeshSpecificationPriv::HasColors(*drawMesh.spec())) ? blender.get() : nullptr;
    this->drawGeometry(this->localToDeviceTransform(),
                       Geometry(drawMesh),
                       PaintParams(paint, primitiveBlender).makeWithMesh(mesh),
                       DefaultFillStyle());
}

void Device::drawImageLattice(const SkImage* image, const SkCanvas::Lattice& lattice,
                              const SkRect& dst, SkFilterMode filter, const SkPaint& paint) {
    SkLatticeIter iter = SkLatticeIter(lattice, dst);

    SkRect nextSrc, nextDst;
    bool nextIsFixedColor = false;
    SkColor nextFixedColor;
    while (iter.next(&nextSrc, &nextDst, &nextIsFixedColor, &nextFixedColor)) {
        if (nextIsFixedColor) {
            PaintParams paintParams(paint, SkColor4f::FromColor(nextFixedColor));
            this->drawGeometry(this->localToDeviceTransform(),
                               Geometry(EdgeAAQuad(nextDst, EdgeAAQuad::Flags::kNone)),
                               paintParams,
                               DefaultFillStyle());
        } else {
            SkCanvas::ImageSetEntry entry(sk_ref_sp(image), nextSrc, nextDst,
                                          /*alpha=*/1.f, SkCanvas::kNone_QuadAAFlags);
            this->drawEdgeAAImageSet(&entry, 1,
                                     /*dstClips=*/nullptr,
                                     /*preViewMatrices=*/nullptr,
                                     SkSamplingOptions(filter),
                                     paint,
                                     SkCanvas::kStrict_SrcRectConstraint);
        }
    }
}

void Device::drawAtlas(SkSpan<const SkRSXform> xform,
                       SkSpan<const SkRect> tex,
                       SkSpan<const SkColor> colors,
                       sk_sp<SkBlender> blender,
                       const SkPaint& paint) {
    if (xform.empty()) {
        return;
    }

    const SkBlender* primitiveBlender = blender ? blender.get()
                                                : GetBlendModeSingleton(SkBlendMode::kSrcOver);
    PaintParams baseParams(paint);
    for (size_t i = 0; i < xform.size(); i++) {
        SkRect r = tex[i];

        SkMatrix mat;
        mat.setRSXform(xform[i]);
        mat.preTranslate(-r.left(), -r.top());

        this->drawGeometry(Transform(SkM44(this->localToDevice() * mat)),
                           Geometry(Shape(Rect(r))),
                           colors.empty()
                                    ? baseParams
                                    : baseParams.makeWithPrimitiveColor(
                                            primitiveBlender,
                                            SkColor4f::FromColor(colors[i])),
                           DefaultFillStyle());
    }
}

void Device::drawOval(const SkRect& oval, const SkPaint& paint) {
    if (paint.getPathEffect()) {
        this->drawGeometryWithPathEffect(this->localToDeviceTransform(),
                                         Geometry(Shape(SkPath::Oval(oval))),
                                         PaintParams(paint),
                                         SkStrokeRec(paint),
                                         paint.getPathEffect());
    } else {
        this->drawRRect(SkRRect::MakeOval(oval), paint);
    }
}

void Device::drawArc(const SkArc& arc, const SkPaint& paint) {
    if (skia_rs_graphite_device_is_arc_oval_fast_path(
                paint.getPathEffect() != nullptr,
                arc.sweepAngle(),
                paint.getStyle() == SkPaint::kFill_Style,
                paint.getStyle() == SkPaint::kStroke_Style,
                static_cast<uint8_t>(paint.getStrokeCap()),
                arc.isWedge())) {
        this->drawRRect(SkRRect::MakeOval(arc.oval()), paint);
    } else {
        this->drawGeometryWithPathEffect(this->localToDeviceTransform(),
                                         Geometry(Shape(arc)),
                                         PaintParams(paint),
                                         SkStrokeRec(paint),
                                         paint.getPathEffect());
    }
}

void Device::drawRRect(const SkRRect& rr, const SkPaint& paint) {
    Shape rrectToDraw;
    SkStrokeRec style(paint);

    if (paint.isAntiAlias()) {
        rrectToDraw.setRRect(rr);
    } else {
        Rect snappedBounds;
        if (style.isFillStyle()) {
            snappedBounds = snap_rect_to_pixels(this->localToDeviceTransform(), rr.rect());
        } else {
            const bool strokeAndFill = style.getStyle() == SkStrokeRec::kStrokeAndFill_Style;
            float strokeWidth = style.getWidth();
            snappedBounds = snap_rect_to_pixels(this->localToDeviceTransform(),
                                                rr.rect(), &strokeWidth);
            style.setStrokeStyle(strokeWidth, strokeAndFill);
        }

        SkRRect snappedRRect;
        snappedRRect.setRectRadii(snappedBounds.asSkRect(), rr.radii().data());
        rrectToDraw.setRRect(snappedRRect);
    }

    this->drawGeometryWithPathEffect(this->localToDeviceTransform(),
                                     Geometry(rrectToDraw),
                                     PaintParams(paint),
                                     style,
                                     paint.getPathEffect());
}

void Device::drawDRRect(const SkRRect& outer, const SkRRect& inner, const SkPaint& paint) {
    if (paint.getPathEffect() || paint.getStyle() != SkPaint::kFill_Style) {
        this->SkDevice::drawDRRect(outer, inner, paint);
        return;
    }

    float outerRadii[4][2];
    float innerRadii[4][2];
    for (int i = 0; i < 4; ++i) {
        SkVector o = outer.radii(static_cast<SkRRect::Corner>(i));
        SkVector in = inner.radii(static_cast<SkRRect::Corner>(i));
        outerRadii[i][0] = o.fX;
        outerRadii[i][1] = o.fY;
        innerRadii[i][0] = in.fX;
        innerRadii[i][1] = in.fY;
    }
    RsTransform t = to_rs_transform(this->localToDeviceTransform());
    RsDRRectDecision dec = skia_rs_graphite_device_analyze_drrect(
            to_rs_rect(outer.rect()),
            outer.isRect(),
            outerRadii,
            to_rs_rect(inner.rect()),
            inner.isRect(),
            innerRadii,
            &t);

    if (dec.kind == 0) {  // FillRect
        this->drawRect(from_rs_rect(dec.rect), paint);
        return;
    } else if (dec.kind == 1 || dec.kind == 2) {  // StrokeRect / StrokeRRect
        SkPaint strokePaint = paint;
        strokePaint.setStroke(true);
        strokePaint.setStrokeWidth(dec.stroke_width);
        strokePaint.setStrokeCap(SkPaint::kButt_Cap);
        strokePaint.setStrokeMiter(4.f);
        strokePaint.setStrokeJoin(static_cast<SkPaint::Join>(dec.join));
        if (dec.kind == 1) {
            this->drawRect(from_rs_rect(dec.rect), strokePaint);
        } else {
            SkVector corners[4];
            for (int i = 0; i < 4; ++i) {
                corners[i] = {dec.radii[i][0], dec.radii[i][1]};
            }
            SkRRect strokeRRect;
            strokeRRect.setRectRadii(from_rs_rect(dec.rect), corners);
            this->drawRRect(strokeRRect, strokePaint);
        }
        return;
    }

    fClip.save();
    fClip.clipShape(this->localToDeviceTransform(),
                    inner.isRect() ? Shape{inner.rect()} : Shape{inner},
                    SkClipOp::kDifference,
                    paint.isAntiAlias() ? ClipStack::PixelSnapping::kNo
                                        : ClipStack::PixelSnapping::kYes);
    if (outer.isRect()) {
        this->drawRect(outer.rect(), paint);
    } else {
        this->drawRRect(outer, paint);
    }
    fClip.restore();
}

void Device::drawPath(const SkPath& path, const SkPaint& paint) {
    if (!paint.getPathEffect() && !path.isInverseFillType()) {
        SkPoint linePts[2];
        if (path.isLine(linePts)) {
            if (paint.getStyle() != SkPaint::kFill_Style) {
                this->drawPoints(SkCanvas::kLines_PointMode, linePts, paint);
            }
            return;
        }
        if (SkRect oval; path.isOval(&oval)) {
            this->drawOval(oval, paint);
            return;
        }
        if (SkRRect rrect; path.isRRect(&rrect)) {
            this->drawRRect(rrect, paint);
            return;
        }
        bool isClosed = false;
        if (SkRect rect; path.isRect(&rect, &isClosed) &&
            (paint.getStyle() == SkPaint::kFill_Style || isClosed)) {
            this->drawRect(rect, paint);
            return;
        }
        SkRect rects[2];
        SkPathDirection dirs[2];
        if (paint.getStyle() == SkPaint::kFill_Style &&
            SkPathPriv::IsNestedFillRects(path, rects, dirs)) {
            if (path.getFillType() == SkPathFillType::kWinding && dirs[0] == dirs[1]) {
                this->drawRect(rects[0], paint);
                return;
            } else {
                this->drawDRRect(SkRRect::MakeRect(rects[0]), SkRRect::MakeRect(rects[1]), paint);
                return;
            }
        }
    }

    this->drawGeometryWithPathEffect(this->localToDeviceTransform(),
                                     Geometry(Shape(path)),
                                     PaintParams(paint),
                                     SkStrokeRec(paint),
                                     paint.getPathEffect());
}

void Device::drawPoints(SkCanvas::PointMode mode, SkSpan<const SkPoint> points,
                        const SkPaint& paint) {
    if (points.empty()) {
        return;
    }
    size_t count = points.size();

    SkStrokeRec stroke(paint, SkPaint::kStroke_Style);
    size_t next = 0;
    if (mode == SkCanvas::kPoints_PointMode) {
        if (paint.getStrokeCap() == SkPaint::kButt_Cap) {
            stroke.setStrokeParams(SkPaint::kSquare_Cap,
                                   paint.getStrokeJoin(),
                                   paint.getStrokeMiter());
        }
    } else {
        next = 1;
        count--;
    }

    const PaintParams paintParams(paint);
    size_t inc = mode == SkCanvas::kLines_PointMode ? 2 : 1;
    for (size_t i = 0; i < count; i += inc) {
        this->drawGeometryWithPathEffect(this->localToDeviceTransform(),
                                         Geometry(Shape(points[i], points[i + next])),
                                         paintParams,
                                         stroke,
                                         paint.getPathEffect());
    }
}

void Device::drawEdgeAAQuad(const SkRect& rect,
                            const SkPoint clip[4],
                            SkCanvas::QuadAAFlags aaFlags,
                            const SkColor4f& color,
                            SkBlendMode mode) {
    SkEnumBitMask<EdgeAAQuad::Flags> flags = static_cast<EdgeAAQuad::Flags>(aaFlags);
    EdgeAAQuad quad = clip ? EdgeAAQuad(clip, flags) : EdgeAAQuad(rect, flags);
    this->drawGeometry(this->localToDeviceTransform(),
                       Geometry(quad),
                       PaintParams(color, mode),
                       DefaultFillStyle());
}

void Device::drawEdgeAAImageSet(const SkCanvas::ImageSetEntry set[], int count,
                                const SkPoint dstClips[], const SkMatrix preViewMatrices[],
                                const SkSamplingOptions& sampling, const SkPaint& paint,
                                SkCanvas::SrcRectConstraint constraint) {
    SkASSERT(count > 0);

    const Transform& localToDevice = this->localToDeviceTransform();
    int dstClipIndex = 0;
    for (int i = 0; i < count; ++i) {
        const auto& entry = SK_UNSAFE_TODO(set[i]);
        SkASSERT(!entry.fHasClip || dstClips);
        SkASSERT(entry.fMatrixIndex < 0 || preViewMatrices);

        const SkRect imageBounds = SkRect::Make(entry.fImage->bounds());
        RsClampImageSetResult clamped = skia_rs_graphite_device_clamp_image_set_src_dst(
                to_rs_rect(imageBounds), to_rs_rect(entry.fSrcRect), to_rs_rect(entry.fDstRect));
        SkRect dstToDraw = from_rs_rect(clamped.clamped_dst);
        SkRect subset = from_rs_rect(clamped.clamped_src);
        SkMatrix localMatrix;
        localMatrix.set9(clamped.local_matrix_9);

        if (!dstToDraw.isEmpty()) {
            PaintParams::SimpleImage imageShader{
                    entry.fImage.get(),
                    &localMatrix,
                    constraint == SkCanvas::kStrict_SrcRectConstraint ? subset : imageBounds,
                    sampling};

            SkEnumBitMask<EdgeAAQuad::Flags> flags = static_cast<EdgeAAQuad::Flags>(entry.fAAFlags);
            EdgeAAQuad quad = entry.fHasClip
                                      ? EdgeAAQuad(SK_UNSAFE_TODO(dstClips + dstClipIndex), flags)
                                      : EdgeAAQuad(dstToDraw, flags);

            const SkMatrix* xtraXform =
                    entry.fMatrixIndex < 0 ? nullptr
                                           : SK_UNSAFE_TODO(&preViewMatrices[entry.fMatrixIndex]);
            this->drawGeometry(xtraXform ? localToDevice.concat(SkM44(*xtraXform)) : localToDevice,
                               Geometry(quad),
                               PaintParams(paint, imageShader, entry.fAlpha),
                               DefaultFillStyle());
        }
        dstClipIndex += 4 * entry.fHasClip;
    }
}

void Device::drawImageRect(const SkImage* image, const SkRect* src, const SkRect& dst,
                           const SkSamplingOptions& sampling, const SkPaint& paint,
                           SkCanvas::SrcRectConstraint constraint) {
    SkCanvas::ImageSetEntry single{sk_ref_sp(image),
                                   src ? *src : SkRect::Make(image->bounds()),
                                   dst,
                                   /*alpha=*/1.f,
                                   SkCanvas::kAll_QuadAAFlags};
    if (!paint.isAntiAlias()) {
        snap_src_and_dst_rect_to_pixels(this->localToDeviceTransform(),
                                        &single.fSrcRect, &single.fDstRect);
    }
    this->drawEdgeAAImageSet(&single, 1, nullptr, nullptr, sampling, paint, constraint);
}

sktext::gpu::AtlasDrawDelegate Device::atlasDelegate() {
    return [&](const sktext::gpu::AtlasSubRun* subRun,
               SkPoint drawOrigin,
               const SkPaint& paint,
               sk_sp<SkRefCnt> subRunStorage,
               sktext::gpu::RendererData rendererData) {
        this->drawAtlasSubRun(subRun, drawOrigin, paint, std::move(subRunStorage), rendererData);
    };
}

void Device::onDrawGlyphRunList(SkCanvas* canvas,
                                const sktext::GlyphRunList& glyphRunList,
                                const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    fRecorder->priv().textBlobCache()->drawGlyphRunList(canvas,
                                                        this->localToDevice(),
                                                        glyphRunList,
                                                        paint,
                                                        this->strikeDeviceInfo(),
                                                        this->atlasDelegate());
}

void Device::drawAtlasSubRun(const sktext::gpu::AtlasSubRun* subRun,
                             SkPoint drawOrigin,
                             const SkPaint& paint,
                             sk_sp<SkRefCnt> subRunStorage,
                             sktext::gpu::RendererData rendererData) {
    ASSERT_SINGLE_OWNER

    const SkBlender* primitiveBlender = subRun->maskFormat() == MaskFormat::kARGB ?
            GetBlendModeSingleton(SkBlendMode::kDstIn) : nullptr;
    const PaintParams paintParams(paint,
                                  primitiveBlender,
                                  /*skipColorXform=*/false,
                                  /*ignoreShader=*/SkToBool(primitiveBlender));
    const bool useGammaCorrectDistanceTable = this->imageInfo().colorSpace() &&
                                              this->imageInfo().colorSpace()->gammaIsLinear();
    const Transform& localToDevice = this->localToDeviceTransform();

    const int subRunEnd = subRun->glyphCount();

    if (!subRun->glyphVector().hasBackendData()) {
        subRun->glyphVector().initBackendData<GlyphData>(this->recorder()->priv().strikeCache(),
                                                         this->recorder(),
                                                         rendererData);
    }

    auto [bounds, maskToDevice] =
            subRun->vertexFiller().boundsAndDeviceMatrix(
                    localToDevice, drawOrigin,
                    fRecorder->priv().caps()->supportBilerpFromGlyphAtlas());

    if (bounds.isEmpty()) {
        return;
    }

    for (int subRunCursor = 0; subRunCursor < subRunEnd;) {
        int glyphsDrawn = 0;
        this->drawGeometry(localToDevice,
                           Geometry(SubRunData(subRun,
                                               subRunStorage,
                                               bounds,
                                               SkM44{maskToDevice},
                                               subRunCursor,
                                               /*glyphCount=*/0,
                                               SkPaintPriv::ComputeLuminanceColor(paint),
                                               useGammaCorrectDistanceTable,
                                               this->surfaceProps().pixelGeometry(),
                                               fRecorder)),
                           paintParams,
                           DefaultFillStyle(),
                           &glyphsDrawn);
        if (glyphsDrawn == 0) {
            return;
        }
        subRunCursor += glyphsDrawn;

        if (subRunCursor < subRunEnd) {
            TRACE_EVENT_INSTANT0("skia.gpu", "Glyph atlas full", TRACE_EVENT_SCOPE_NAME_THREAD);
            fRecorder->priv().flushTrackedDevices(SK_DUMP_TASKS_CODE("Device::drawAtlasSubRun"));
        }
    }
}

void Device::drawGeometryWithPathEffect(const Transform& localToDevice,
                                        Geometry&& geometry,
                                        const PaintParams& paint,
                                        SkStrokeRec style,
                                        const SkPathEffect* pathEffect) {
    if (pathEffect && localToDevice.valid()) {
        SkASSERT(geometry.isShape());

        float maxScaleFactor = localToDevice.maxScaleFactor();
        if (localToDevice.type() == Transform::Type::kPerspective) {
            auto bounds = geometry.bounds();
            float tl = std::get<1>(localToDevice.scaleFactors({bounds.left(), bounds.top()}));
            float tr = std::get<1>(localToDevice.scaleFactors({bounds.right(), bounds.top()}));
            float br = std::get<1>(localToDevice.scaleFactors({bounds.right(), bounds.bot()}));
            float bl = std::get<1>(localToDevice.scaleFactors({bounds.left(), bounds.bot()}));
            maxScaleFactor = std::max(std::max(tl, tr), std::max(bl, br));
        }

        style.setResScale(maxScaleFactor);
        SkPathBuilder builder;
        if (pathEffect->filterPath(&builder, geometry.shape().asPath(),
                                   &style, nullptr, localToDevice)) {
            SkPath dst = builder.detach();
            dst.setIsVolatile(true);
            geometry.setShape(Shape(dst));
        } else {
            SKIA_LOG_W("Path effect failed to apply, drawing original path.");
        }
    }

    this->drawGeometry(localToDevice, std::move(geometry), paint, style);
}

void Device::drawGeometry(const Transform& localToDevice,
                          Geometry&& geometry,
                          const PaintParams& paint,
                          SkStrokeRec style,
                          int* subRunGlyphsDrawn) {
    ASSERT_SINGLE_OWNER
    if (subRunGlyphsDrawn) {
        *subRunGlyphsDrawn = 0;
    }

    struct ScopedScratchReadCleanup {
        DrawContext* fDC;
        ~ScopedScratchReadCleanup() { fDC->discardScratchReadDependencies(); }
    } cleanupScratchReads{fDC.get()};

    if (!localToDevice.valid()) {
        SKIA_LOG_W("Skipping draw with non-invertible/non-finite transform.");
        return;
    }

    if (geometry.isShape() && localToDevice.type() == Transform::Type::kPerspective &&
        !is_simple_shape(geometry.shape(), localToDevice, style.getStyle())) {
        SkPath devicePath = geometry.shape().asPath().makeTransform(localToDevice.matrix().asM33());
        devicePath.setIsVolatile(true);
        this->drawGeometry(Transform::Identity(), Geometry(Shape(devicePath)), paint, style);
        return;
    }

    if (geometry.isShape() && geometry.shape().inverted() && style.isHairlineStyle()) {
        geometry.shape().setInverted(false);
    }

    ScopedDrawBuilder scopedDrawBuilder(fRecorder);

    ClipStack::ElementList clipElements;
    Clip clip = fClip.visitClipStackForDraw(localToDevice, &geometry, &style, &clipElements);
    if (clip.isClippedOut()) {
        return;
    }

    auto [renderer, pathAtlas] = this->chooseRenderer(localToDevice,
                                                      geometry,
                                                      style,
                                                      clip.transformedShapeBounds());
    if (!renderer && !pathAtlas) {
        SKIA_LOG_W("Skipping draw with no supported renderer or PathAtlas.");
        return;
    }

    if (!renderer || renderer->outsetBoundsForAA()) {
        clip.outsetBoundsForAA();
    }
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (renderer && renderer->step(0).renderStepID() == RenderStep::RenderStepID::kEndCap) {
        clip.outsetBoundsToGrid();
    }
#endif

    TextureFormat format = fDC->target().proxy()->format();
    ShadingParams shading{fRecorder->priv().caps(),
                          paint,
                          clip.nonMSAAClip(),
                          clip.shader(),
                          renderer ? renderer->coverage() : Coverage::kSingleChannel,
                          format};

    int numNewRenderSteps = 1;
    SkStrokeRec::Style styleType = style.getStyle();
    if (renderer) {
        numNewRenderSteps = renderer->numRenderSteps();
#if defined(SK_ENABLE_SPARSE_STRIPS)
        if (renderer->step(0).renderStepID() == RenderStep::RenderStepID::kEndCap) {
            numNewRenderSteps +=
                fRecorder->priv().rendererProvider()->sparseStripsWideTile()->numRenderSteps();
        } else
#endif
        if (styleType == SkStrokeRec::kFill_Style && renderer->useNonAAInnerFill()) {
            numNewRenderSteps +=
                fRecorder->priv().rendererProvider()->nonAABounds()->numRenderSteps();
        }
    }

#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (renderer && renderer->step(0).renderStepID() == RenderStep::RenderStepID::kEndCap) {
        SkASSERT(localToDevice.valid());
        SkASSERT(fStripGenerator);
        SkASSERT(style.isFillStyle());

        const SkPath& finalPath = geometry.shape().asPath();
        SkMatrix ctm = localToDevice.matrix().asM33();

        SkIRect clipBounds = clip.drawBounds().asSkIRect();
        if (!fStripGenerator->processGeometry(finalPath, ctm, clipBounds)) {
            SKIA_LOG_E("Failed to process geometry for sparse strips!");
            return;
        }
        if (fStripGenerator->ends().empty() && fStripGenerator->wides().empty()) {
            SKIA_LOG_W("Skipping draw with empty sparse strips geometry.");
            return;
        }

        if (fStripGenerator->hasNullCaps()) {
            fRecorder->priv().flushTrackedDevices(
                    SK_DUMP_TASKS_CODE("Device::drawGeometry Flush Before Draw"));
            if (!fStripGenerator->cleanupNullCaps()) {
                SKIA_LOG_E("Failed to cleanup null endcaps after flush!");
                return;
            }
        }
    }
#endif

    DstReadStrategy dstReadStrategy = shading.dstReadRequired() ?
                                      fDC->dstReadStrategy() : DstReadStrategy::kNoneRequired;
    const bool needsFlush =
            this->needsFlushBeforeDraw(numNewRenderSteps, clipElements, dstReadStrategy);
    if (needsFlush) {
        if (skia_rs_graphite_device_exceeds_single_pass_render_steps(
                    numNewRenderSteps, clipElements.size())) {
            SKIA_LOG_W("Skipping draw: clip stack requires too many render steps for a single "
                       "pass.");
            return;
        }

        if (pathAtlas != nullptr) {
            fRecorder->priv().flushTrackedDevices(
                    SK_DUMP_TASKS_CODE("Device::drawGeometry Flush Before Draw"));
        } else {
            this->flushPendingWork(/*drawContext=*/nullptr);
        }
    }

    SkEnumBitMask<KeyGenFlags> keyGenFlags = KeyGenFlags::kDefault;
    if (renderer && (renderer->useNonAAInnerFill() || renderer->coverage() == Coverage::kNone)) {
        keyGenFlags |= KeyGenFlags::kPreferFixedSrcBlend;
    }
    if (geometry.isMesh()) {
        keyGenFlags |= KeyGenFlags::kDisableSamplingOptimization;
    }
    KeyContext keyContext{fRecorder,
                          fDC.get(),
                          scopedDrawBuilder.builder(),
                          scopedDrawBuilder.gatherer(),
                          localToDevice.matrix(),
                          clip.drawBounds().asSkRect(),
                          fDC->colorInfo(),
                          keyGenFlags,
                          paint.color()};
    auto keyResult = shading.toKey(keyContext);
    if (!keyResult) {
        SKIA_LOG_W("Key context creation failed in Device::drawGeometry, draw dropped!");
        return;
    }
    auto [paintID, dstUsage] = *keyResult;

    const bool overwritesAllPixels = dstUsage == DstUsage::kNone &&
                                     geometry.isShape() &&
                                     geometry.shape().isFloodFill() &&
                                     !fDC->target().proxy()->isFullyLazy() &&
                                     clipElements.empty() &&
                                     clip.scissor().contains(this->bounds());
    if (overwritesAllPixels) {
        if (fCurrentDepth != DrawOrder::kClearDepth) {
            if (!fRecorder->priv().caps()->useDrawListLayer()) {
                fColorDepthBoundsManager->reset();
                fDisjointStencilSet->reset();
            }
            fCurrentDepth = DrawOrder::kClearDepth;
        }

        if (std::optional<SkColor4f> color = extract_paint_color(paint, fDC->colorInfo())) {
            fDC->clear(*color);
            return;
        } else {
            fDC->discard();
        }
    }

    if (pathAtlas != nullptr) {
        std::optional<CoverageMaskShape> atlasMask;
        std::tie(renderer, atlasMask) = pathAtlas->addShape(clip,
                                                            geometry.shape(),
                                                            localToDevice,
                                                            style);

        if (!atlasMask && !needsFlush) {
            fRecorder->priv().flushTrackedDevices(
                    SK_DUMP_TASKS_CODE("Device::drawGeometry Atlas Flush"));

            std::tie(renderer, atlasMask) = pathAtlas->addShape(clip,
                                                                geometry.shape(),
                                                                localToDevice,
                                                                style);
        }

        if (!atlasMask) {
            SKIA_LOG_E("Failed to add shape to atlas!");
            return;
        }
        SkASSERT(renderer && renderer->numRenderSteps() == 1 && !renderer->emitsPrimitiveColor());
        geometry.setCoverageMaskShape(*atlasMask);
        styleType = SkStrokeRec::kFill_Style;
        fAtlasedPathCount++;
    } else if (geometry.isSubRun()) {
        const SubRunData& subRunData = geometry.subRunData();
        sktext::gpu::GlyphVector& glyphVector = subRunData.subRun()->glyphVector();
        auto& glyphData = glyphVector.accessBackendData<GlyphData>();
        const int begin = subRunData.startGlyphIndex();
        const int end = subRunData.subRun()->glyphCount();
        auto [ok, glyphsRegenerated] =
                glyphData.regenerateAtlas(begin, end, glyphVector, fRecorder);
        if (ok && glyphsRegenerated == 0) {
            fRecorder->priv().flushTrackedDevices(
                    SK_DUMP_TASKS_CODE("Device::drawGeometry Glyph Atlas Flush"));
            std::tie(ok, glyphsRegenerated) =
                    glyphData.regenerateAtlas(begin, end, glyphVector, fRecorder);
        }
        if (!ok || glyphsRegenerated == 0) {
            return;
        }
        geometry.setGlyphCount(glyphsRegenerated);
        SkASSERT(subRunGlyphsDrawn);
        *subRunGlyphsDrawn = glyphsRegenerated;
    }

    const bool avoidDepthMode = fDC->avoidDepth();
    fCurrentDepth = fCurrentDepth.next();
    DrawOrder order(fCurrentDepth);
    Rect innerFillBounds = Rect::InfiniteInverted();

    if ((dstUsage & DstUsage::kDstOnlyUsedByRenderer) &&
            styleType == SkStrokeRec::kFill_Style &&
            renderer->useNonAAInnerFill() &&
            !avoidDepthMode) {
        innerFillBounds = get_inner_bounds(geometry, localToDevice);
        if (!innerFillBounds.isEmptyNegativeOrNaN()) {
            fCurrentDepth = fCurrentDepth.next();
        }
    }

    auto [clipOrder, clipLayer] = fClip.updateClipStateForDraw(
            clip, clipElements, fColorDepthBoundsManager.get(), fCurrentDepth);

    order.dependsOnPaintersOrder(clipOrder);
    bool useDrawListLayer = fRecorder->priv().caps()->useDrawListLayer();
    if (!useDrawListLayer) {
        if ((dstUsage & DstUsage::kDependsOnDst) || avoidDepthMode) {
            CompressedPaintersOrder prevDraw =
                fColorDepthBoundsManager->getMostRecentDraw(clip.drawBounds());
            order.dependsOnPaintersOrder(prevDraw);
        }

        if (renderer->depthStencilFlags() & DepthStencilFlags::kStencil) {
            SkASSERT(!avoidDepthMode);
            DisjointStencilIndex setIndex = fDisjointStencilSet->add(order.paintOrder(),
                                                                    clip.drawBounds());
            order.dependsOnStencil(setIndex);
        } else if (!(dstUsage & DstUsage::kDependsOnDst) &&
                   styleType == SkStrokeRec::kFill_Style &&
                   ((geometry.isEdgeAAQuad() && geometry.edgeAAQuad().isRect()) ||
                    (geometry.isShape() && geometry.shape().isRect())) && !avoidDepthMode) {
            order.reverseDepthAsStencil();
        }
    }

#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (renderer->step(0).renderStepID() == RenderStep::RenderStepID::kEndCap) {
        const auto& ends = fStripGenerator->ends();
        const auto& wides = fStripGenerator->wides();

        const RendererProvider* renderers = fRecorder->priv().rendererProvider();
        if (!ends.empty()) {
            fDC->recordDraw(renderers->sparseStripsEndCap(), localToDevice, Geometry(ends), clip,
                            order, paintID, dstUsage, scopedDrawBuilder.gatherer(), nullptr,
                            clipLayer);
        }
        if (!wides.empty()) {
            fDC->recordDraw(renderers->sparseStripsWideTile(), localToDevice, Geometry(wides), clip,
                            order, paintID, dstUsage, scopedDrawBuilder.gatherer(), nullptr,
                            clipLayer);
        }
    } else
#endif
    {
        if (fCurrentDepth == order.depth().next()) {
            SkASSERT(!innerFillBounds.isEmptyNegativeOrNaN());
            DrawOrder orderWithoutCoverage{fCurrentDepth};
            orderWithoutCoverage.dependsOnPaintersOrder(clipOrder);
            orderWithoutCoverage.reverseDepthAsStencil();

            UniquePaintParamsID opaqueID = shading.optimizeForOpacity(keyContext, paintID);
            fDC->recordDraw(fRecorder->priv().rendererProvider()->nonAABounds(), localToDevice,
                            Geometry(Shape(innerFillBounds)), clip, orderWithoutCoverage,
                            opaqueID, DstUsage::kNone, scopedDrawBuilder.gatherer(),
                            /*stroke=*/nullptr, clipLayer);
            order.dependsOnPaintersOrder(orderWithoutCoverage.paintOrder());
        }

        StrokeStyle stroke(style.getWidth(), style.getMiter(), style.getJoin(), style.getCap());
        fDC->recordDraw(renderer, localToDevice, geometry, clip, order, paintID, dstUsage,
                        scopedDrawBuilder.gatherer(),
                        styleType == SkStrokeRec::kFill_Style ? nullptr : &stroke,
                        clipLayer);
    }
    fDC->commitScratchReadDependencies(fRecorder);

    if (!useDrawListLayer) {
        fColorDepthBoundsManager->recordDraw(clip.drawBounds(), order.paintOrder());
    }
}

void Device::drawClipShape(const Transform& localToDevice,
                           const Shape& shape,
                           const Clip& clip,
                           DrawOrder order) {
    ScopedDrawBuilder scopedDrawBuilder(fRecorder);

    auto renderer = this->chooseMSAARenderer(shape,
                                             DefaultFillStyle(),
                                             clip.transformedShapeBounds());
    if (!renderer) {
        SKIA_LOG_W("Skipping clip with no supported path renderer.");
        return;
    } else if (!fRecorder->priv().caps()->useDrawListLayer() &&
               (renderer->depthStencilFlags() & DepthStencilFlags::kStencil)) {
        SkASSERT(!fRecorder->priv().caps()->avoidDepthMode());
        DisjointStencilIndex setIndex = fDisjointStencilSet->add(order.paintOrder(),
                                                                 clip.drawBounds());
        order.dependsOnStencil(setIndex);
    }

    SkASSERT(fDC->pendingRenderSteps() + renderer->numRenderSteps() <= DrawList::kMaxRenderSteps);
    SkASSERT(renderer->coverage() == Coverage::kNone && renderer->requiresMSAA());

    if (localToDevice.type() == Transform::Type::kPerspective) {
        SkPath devicePath = shape.asPath().makeTransform(localToDevice.matrix().asM33());
        fDC->recordDraw(renderer, Transform::Identity(), Geometry(Shape(devicePath)), clip, order,
                        UniquePaintParamsID::Invalid(), DstUsage::kNone,
                        scopedDrawBuilder.gatherer(), /*stroke=*/nullptr);
    } else {
        fDC->recordDraw(renderer, localToDevice, Geometry(shape), clip, order,
                        UniquePaintParamsID::Invalid(), DstUsage::kNone,
                        scopedDrawBuilder.gatherer(), /*stroke=*/nullptr);
    }
    if (order.depth() > fCurrentDepth) {
        fCurrentDepth = order.depth();
    }
}

std::pair<DrawParams*, Layer*> Device::drawClipShapeImmediate(const Transform& localToDevice,
                                                              const Shape& shape,
                                                              const Clip& clip,
                                                              DrawOrder order) {
    ScopedDrawBuilder scopedDrawBuilder(fRecorder);
    auto renderer = this->chooseMSAARenderer(shape,
                                             DefaultFillStyle(),
                                             clip.transformedShapeBounds());
    if (!renderer) {
        SKIA_LOG_W("Skipping clip with no supported path renderer.");
        return {nullptr, {}};
    }

    SkASSERT(fDC->pendingRenderSteps() + renderer->numRenderSteps() <= DrawList::kMaxRenderSteps);

    if (localToDevice.type() == Transform::Type::kPerspective) {
        SkPath devicePath = shape.asPath().makeTransform(localToDevice.matrix().asM33());
        return fDC->recordDraw(renderer, Transform::Identity(), Geometry(Shape(devicePath)), clip,
                               order, UniquePaintParamsID::Invalid(), DstUsage::kNone,
                               scopedDrawBuilder.gatherer(), /*stroke=*/{});
    } else {
        return fDC->recordDraw(renderer, localToDevice, Geometry(shape), clip, order,
                               UniquePaintParamsID::Invalid(), DstUsage::kNone,
                               scopedDrawBuilder.gatherer(), /*stroke=*/{});
    }
}

void Device::updateNextDepthForClipping(PaintersDepth depth) {
    if (depth > fCurrentDepth) {
        fCurrentDepth = depth;
    }
}

std::pair<const Renderer*, PathAtlas*> Device::chooseRenderer(const Transform& localToDevice,
                                                              const Geometry& geometry,
                                                              const SkStrokeRec& style,
                                                              const Rect& drawBounds) const {
    const RendererProvider* renderers = fRecorder->priv().rendererProvider();
    SkASSERT(renderers);
    SkStrokeRec::Style type = style.getStyle();

#if defined(SK_ENABLE_SPARSE_STRIPS)
    SkASSERT(!geometry.isEndCaps() && !geometry.isWideTiles());
#endif

    if (geometry.isSubRun()) {
        sktext::gpu::RendererData rendererData = geometry.subRunData().rendererData();
        if (!rendererData.isSDF) {
            return {renderers->bitmapText(rendererData.isLCD, rendererData.maskFormat), nullptr};
        }
        bool useLCD = rendererData.isLCD &&
                      geometry.subRunData().pixelGeometry() != kUnknown_SkPixelGeometry;
        return {renderers->sdfText(useLCD), nullptr};
    } else if (geometry.isVertices()) {
        SkVerticesPriv info(geometry.vertices()->priv());
        return {renderers->vertices(info.hasColors(), info.hasTexCoords()), nullptr};
    } else if (geometry.isMesh()) {
        return {renderers->mesh(), nullptr};
    } else if (geometry.isCoverageMaskShape()) {
        return {renderers->coverageMask(), nullptr};
    } else if (geometry.isEdgeAAQuad()) {
        SkASSERT(style.isFillStyle());
        const EdgeAAQuad& quad = geometry.edgeAAQuad();
#if defined(SK_SKIP_PIXELALIGNED_QUAD_CHECK_GRAPHITE)
        if (quad.isRect() && quad.edgeFlags() == EdgeAAQuad::Flags::kNone) {
            return {renderers->nonAABounds(), nullptr};
        } else {
            return {renderers->perEdgeAAQuad(), nullptr};
        }
#else
        RsTransform t = to_rs_transform(localToDevice);
        uint8_t choice = skia_rs_graphite_device_choose_edge_aa_quad_renderer(
                quad.isRect(),
                static_cast<uint8_t>(quad.edgeFlags().value()),
                to_rs_grect(quad.bounds()),
                &t);
        if (choice == 6) {  // NonAABounds
            return {renderers->nonAABounds(), nullptr};
        } else {
            return {renderers->perEdgeAAQuad(), nullptr};
        }
#endif
    } else if (geometry.isAnalyticBlur()) {
        return {renderers->analyticBlur(), nullptr};
    } else if (geometry.isAnalyticRRectBlur()) {
        return {renderers->analyticRRectBlur(), nullptr};
    } else if (!geometry.isShape()) {
        return {nullptr, nullptr};
    }

    const Shape& shape = geometry.shape();
    if (is_simple_shape(shape, localToDevice, type)) {
        SkASSERT(type != SkStrokeRec::kStrokeAndFill_Style);
        bool pixelAlignedRect = false;
        if (shape.isRect() && style.isFillStyle()) {
            pixelAlignedRect = is_pixel_aligned(shape.rect(), localToDevice);
        }

        if (shape.isEmpty() || pixelAlignedRect) {
            SkASSERT(!shape.isEmpty() || shape.inverted());
            return {renderers->nonAABounds(), nullptr};
        } else {
            return {renderers->analyticRRect(), nullptr};
        }
    }

    if (shape.isArc()) {
        RsTransform t = to_rs_transform(localToDevice);
        if (skia_rs_graphite_device_can_use_circular_arc_renderer(
                    shape.arc().sweepAngle(),
                    shape.arc().oval().width(),
                    shape.arc().oval().height(),
                    shape.arc().isWedge(),
                    &t,
                    to_rs_grect(drawBounds),
                    static_cast<int32_t>(style.getStyle()),
                    static_cast<uint8_t>(style.getCap()))) {
            return {renderers->circularArc(), nullptr};
        }
    }

    AtlasProvider* atlasProvider = fRecorder->priv().getOrCreateAtlasProvider();
    PathRendererStrategy strategy = renderers->pathRendererStrategy();
    PathAtlas* computeAtlas = nullptr;
    bool computeSuitable = false;
    if (strategy == PathRendererStrategy::kComputeAnalyticAA ||
        strategy == PathRendererStrategy::kComputeMSAA16 ||
        strategy == PathRendererStrategy::kComputeMSAA8) {
        computeAtlas = fDC->getComputePathAtlas(fRecorder);
        SkASSERT(computeAtlas);
        computeSuitable = computeAtlas->isSuitableForAtlasing(drawBounds, fClip.conservativeBounds());
    }

#if defined(SK_ENABLE_SPARSE_STRIPS)
    constexpr bool kSparseStripsEnabled = true;
#else
    constexpr bool kSparseStripsEnabled = false;
#endif

    uint8_t choice = skia_rs_graphite_device_choose_path_strategy_renderer(
            static_cast<uint8_t>(strategy),
            computeSuitable,
            fAtlasedPathCount,
            fRecorder->priv().caps()->minPathSizeForMSAA(),
            to_rs_grect(drawBounds),
            kSparseStripsEnabled,
            static_cast<int32_t>(type),
            shape.convex(),
            shape.inverted(),
            shape.isPath(),
            shape.isPath() ? shape.path().countVerbs() : 0);

    switch (choice) {
        case 12:  // ComputePathAtlas
            return {nullptr, computeAtlas};
        case 13:  // RasterPathAtlas
            return {nullptr, atlasProvider->getRasterPathAtlas()};
#if defined(SK_ENABLE_SPARSE_STRIPS)
        case 14:  // SparseStripsEndCap
            return {renderers->sparseStripsEndCap(), nullptr};
#endif
        case 15:  // TessellatedStrokes
            return {renderers->tessellatedStrokes(shape.inverted()), nullptr};
        case 16:  // ConvexTessellatedWedges
            return {renderers->convexTessellatedWedges(), nullptr};
        case 17:  // StencilTessellatedWedges
            return {renderers->stencilTessellatedWedges(shape.fillType()), nullptr};
        case 18:  // StrokeAndFillTessellatedWedges
            return {renderers->strokeAndFillTessellatedWedges(shape.fillType()), nullptr};
        case 19:  // StencilTessellatedCurvesAndTris
            return {renderers->stencilTessellatedCurvesAndTris(shape.fillType()), nullptr};
        case 20:  // StrokeAndFillTessellatedCurvesAndTris
            return {renderers->strokeAndFillTessellatedCurvesAndTris(shape.fillType()), nullptr};
        default:
            return {this->chooseMSAARenderer(geometry.shape(), style, drawBounds), nullptr};
    }
}

const Renderer* Device::chooseMSAARenderer(const Shape& shape,
                                           const SkStrokeRec& style,
                                           const Rect& drawBounds) const {
    const RendererProvider* renderers = fRecorder->priv().rendererProvider();
    uint8_t choice = skia_rs_graphite_device_choose_msaa_renderer(
            static_cast<int32_t>(style.getStyle()),
            shape.convex(),
            shape.inverted(),
            shape.isPath(),
            shape.isPath() ? shape.path().countVerbs() : 0,
            to_rs_grect(drawBounds));
    switch (choice) {
        case 15:
            return renderers->tessellatedStrokes(shape.inverted());
        case 16:
            return renderers->convexTessellatedWedges();
        case 17:
            return renderers->stencilTessellatedWedges(shape.fillType());
        case 18:
            return renderers->strokeAndFillTessellatedWedges(shape.fillType());
        case 19:
            return renderers->stencilTessellatedCurvesAndTris(shape.fillType());
        case 20:
            return renderers->strokeAndFillTessellatedCurvesAndTris(shape.fillType());
        default:
            SkUNREACHABLE;
    }
}

sk_sp<Task> Device::lastDrawTask() const {
    SkASSERT(this->isScratchDevice());
    return fLastTask;
}

void Device::flushPendingWork(DrawContext* drawContext) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);

    SkASSERT(fRecorder);
    SkASSERT(fScopedRecordingID == 0 || fScopedRecordingID == fRecorder->priv().nextRecordingID());

    if (fDC->modifiesTarget() && fMustFlushDependencies) {
        fMustFlushDependencies = false;
        fRecorder->priv().flushTrackedDevices(fDC->target().proxy());
    }

    SkASSERT(!fIsFlushing);
    SkDEBUGCODE(fIsFlushing = true;)

    this->internalFlush();
    sk_sp<Task> drawTask = fDC->snapDrawTask();
    if (drawContext) {
        drawContext->recordDependency(std::move(drawTask));
    } else {
        if (this->isScratchDevice()) {
            fLastTask = drawTask;
        } else {
            fLastTask = nullptr;
        }

        if (drawTask) {
            fRecorder->priv().add(std::move(drawTask));
        }
    }

    SkDEBUGCODE(fIsFlushing = false;)
}

void Device::resetStorageCache() {
    fDC->storageContext()->resetCache();
}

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

bool Device::needsFlushBeforeDraw(int numNewRenderSteps,
                                  SkSpan<const ClipStack::Element* const> clipElements,
                                  DstReadStrategy dstReadStrategy) {
    int clipElementsToRecord = fRecorder->priv().caps()->useDrawListLayer()
                                       ? ClipStack::CountPendingElementDraws(clipElements)
                                       : fClip.maxDeferredClipDraws();
    return skia_rs_graphite_device_needs_flush_before_draw(
            fDC->pendingRenderSteps(),
            numNewRenderSteps,
            clipElementsToRecord,
            static_cast<uint8_t>(dstReadStrategy));
}

void Device::drawSpecial(SkSpecialImage* special,
                         const SkMatrix& localToDevice,
                         const SkSamplingOptions& sampling,
                         const SkPaint& paint,
                         SkCanvas::SrcRectConstraint constraint) {
    SkASSERT(!paint.getMaskFilter() && !paint.getImageFilter());

    sk_sp<SkImage> img = special->asImage();
    if (!img || !as_IB(img)->isGraphiteBacked()) {
        SKIA_LOG_W("Couldn't get Graphite-backed special image as image");
        return;
    }

    SkRect src = SkRect::Make(special->subset());
    SkRect dst = SkRect::MakeIWH(special->width(), special->height());
    SkASSERT(img->bounds().contains(src) && !dst.isEmpty());

    SkMatrix localMatrix = *SkMatrix::Rect2Rect(src, dst);
    SkRect subset = constraint == SkCanvas::kStrict_SrcRectConstraint ?
            src : SkRect::Make(img->bounds());
    PaintParams::SimpleImage imageShader{img.get(), &localMatrix, subset, sampling};

    EdgeAAQuad::Flags aaFlags = paint.isAntiAlias() ? EdgeAAQuad::Flags::kAll
                                                    : EdgeAAQuad::Flags::kNone;
    this->drawGeometry(Transform(SkM44(localToDevice)),
                       Geometry(EdgeAAQuad(dst, aaFlags)),
                       PaintParams(paint, imageShader),
                       DefaultFillStyle());
}

void Device::drawCoverageMask(const SkSpecialImage* mask,
                              const SkMatrix& maskToDevice,
                              const SkSamplingOptions& sampling,
                              const SkPaint& paint) {
    CoverageMaskShape::MaskInfo maskInfo{/*fTextureOrigin=*/mask->subset().topLeft(),
                                         /*fMaskSize=*/mask->dimensions()};

    auto maskProxyView = AsView(mask->asImage());
    if (!maskProxyView) {
        SKIA_LOG_W("Couldn't get Graphite-backed special image as texture proxy view");
        return;
    }

    static_cast<Image_Base*>(mask->asImage().get())->notifyInUse(fRecorder, fDC.get());

    CoverageMaskShape maskShape{Shape{Rect::WH((float)mask->width(), (float)mask->height())},
                                maskProxyView.refProxy(),
                                SkM44(maskToDevice),
                                maskInfo};

    this->drawGeometry(this->localToDeviceTransform(),
                       Geometry(maskShape),
                       PaintParams(paint),
                       DefaultFillStyle());
}

sk_sp<SkSpecialImage> Device::snapSpecial(const SkIRect& subset, bool forceCopy) {
    sk_sp<Image> deviceImage;
    SkIRect finalSubset;

    if (forceCopy || !this->isTexturable()) {
        deviceImage = this->makeImageCopy(
                subset, Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kApprox);
        finalSubset = SkIRect::MakeSize(subset.size());
    } else {
        if (fRecorder) {
            this->flushPendingWork(/*drawContext=*/nullptr);
        }
        deviceImage = Image::WrapDevice(sk_ref_sp(this));
        finalSubset = subset;
    }

    if (!deviceImage) {
        return nullptr;
    }

    return SkSpecialImages::MakeGraphite(
            fRecorder, finalSubset, std::move(deviceImage), this->surfaceProps());
}

sk_sp<skif::Backend> Device::createImageFilteringBackend(const SkSurfaceProps& surfaceProps,
                                                         SkColorType colorType) const {
    return skif::MakeGraphiteBackend(fRecorder, surfaceProps, colorType);
}

const TextureProxyView& Device::target() const { return fDC->target(); }

bool Device::isTexturable() const { return fDC->isTexturable(); }

bool Device::isScratchDevice() const {
    const TextureProxy* proxy = fDC->target().proxy();
    return !proxy->isInstantiated() && !proxy->isLazy();
}

sk_sp<sktext::gpu::Slug> Device::convertGlyphRunListToSlug(const sktext::GlyphRunList& glyphRunList,
                                                           const SkPaint& paint) {
    return sktext::gpu::SlugImpl::Make(this->localToDevice(),
                                       glyphRunList,
                                       paint,
                                       this->strikeDeviceInfo(),
                                       SkStrikeCache::GlobalStrikeCache());
}

void Device::drawSlug(SkCanvas* canvas, const sktext::gpu::Slug* slug, const SkPaint& paint) {
    auto slugImpl = static_cast<const sktext::gpu::SlugImpl*>(slug);
    if (!slugImpl->canDraw(this->localToDevice(),
                           fRecorder->priv().caps()->supportBilerpFromGlyphAtlas())) {
        return;
    }
    slugImpl->subRuns()->draw(canvas, slugImpl->origin(), paint, slugImpl, this->atlasDelegate());
}

bool Device::drawBlurredRRect(const SkRRect& rrect, const SkPaint& paint,
                              SkV2 localSigma, float deviceSigma) {
    if (skgpu::BlurIsEffectivelyIdentity(deviceSigma)) {
        this->drawRRect(rrect, paint);
        return true;
    }

    SkRRect rrectToBlur;
    if (paint.isAntiAlias()) {
        rrectToBlur = rrect;
    } else {
        const SkMatrix& matrix = this->localToDevice();
        Rect snappedRect = rrect.rect();
        SkSize layerScale;
        if (matrix.isScaleTranslate()) {
            snappedRect = snap_rect_to_pixels(this->localToDeviceTransform(), snappedRect);
        } else {
            SkAssertResult(matrix.decomposeScale(&layerScale, nullptr));
            snappedRect = snap_rect_to_pixels(
                    Transform(SkM44::Scale(layerScale.width(), layerScale.height())), snappedRect);
        }
        rrectToBlur = SkRRect::MakeRectRadii(snappedRect.asSkRect(), rrect.radii().data());
    }

#if defined(SK_SUPPORT_LEGACY_GRAPHITE_RRECT_BLUR)
    std::optional<AnalyticBlurMask> analyticBlur = AnalyticBlurMask::Make(
            this->recorder(), this->localToDeviceTransform(), deviceSigma, rrectToBlur);
    if (!analyticBlur) {
        return false;
    }
    Geometry geometry = Geometry(*analyticBlur);
#else
    std::optional<AnalyticRRectBlurMask> analyticRRectBlur = AnalyticRRectBlurMask::Make(
            this->recorder(), this->localToDeviceTransform(), localSigma, rrectToBlur);
    if (!analyticRRectBlur) {
        return false;
    }
    Geometry geometry = Geometry(*analyticRRectBlur);
#endif

    this->drawGeometry(this->localToDeviceTransform(),
                       std::move(geometry),
                       PaintParams(paint),
                       SkStrokeRec(paint));
    return true;
}

}  // namespace skgpu::graphite
