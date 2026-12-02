/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.24 (`skia-rs-graphite-device`),
// covering:
//   - src/gpu/graphite/AtlasProvider.cpp
//   - src/gpu/graphite/DrawAtlas.cpp
//   - src/gpu/graphite/PathAtlas.cpp
//   - src/gpu/graphite/RasterPathAtlas.cpp
//   - src/gpu/graphite/RasterPathUtils.cpp
//   - src/gpu/graphite/ComputePathAtlas.cpp
//   - src/gpu/graphite/text/GlyphData.cpp
//   - src/gpu/graphite/text/TextAtlasManager.cpp
//   - src/gpu/graphite/text/TextStrike.cpp

#include "src/gpu/graphite/AtlasProvider.h"
#include "src/gpu/graphite/ComputePathAtlas.h"
#include "src/gpu/graphite/DrawAtlas.h"
#include "src/gpu/graphite/PathAtlas.h"
#include "src/gpu/graphite/RasterPathAtlas.h"
#include "src/gpu/graphite/RasterPathUtils.h"
#include "src/gpu/graphite/text/GlyphData.h"
#include "src/gpu/graphite/text/TextAtlasManager.h"
#include "src/gpu/graphite/text/TextStrike.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFixed.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkLog.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMath.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTLogic.h"
#include "include/private/SkTPin.h"
#include "include/private/SkTo.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkBlitter_A8.h"
#include "src/core/SkDistanceFieldGen.h"
#include "src/core/SkFloatBits.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkIPoint16.h"
#include "src/core/SkMask.h"
#include "src/core/SkMasks.h"
#include "src/core/SkMathPriv.h"
#include "src/core/SkStrike.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkSwizzlePriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkZip.h"
#include "src/gpu/MaskFormat.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ClipAtlasManager.h"
#include "src/gpu/graphite/ProxyCache.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureUtils.h"
#include "src/gpu/graphite/draw/DrawContext.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/draw/DrawWriter.h"
#include "src/gpu/graphite/geom/Shape.h"
#include "src/gpu/graphite/geom/Transform.h"
#include "src/gpu/graphite/task/UploadTask.h"
#include "src/sksl/SkSLUtil.h"
#include "src/text/gpu/GlyphUtils.h"
#include "src/text/gpu/GlyphVector.h"
#include "src/text/gpu/StrikeCache.h"
#include "src/text/gpu/SubRunAllocator.h"
#include "src/text/gpu/VertexFiller.h"

#if defined(SK_ENABLE_SPARSE_STRIPS)
#include "src/gpu/graphite/sparse_strips/AlphaAtlasManager.h"
#endif

#ifdef SK_ENABLE_VELLO_SHADERS
#include "src/gpu/graphite/ContextOptionsPriv.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"
#endif

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <new>
#include <tuple>
#include <utility>
#include <vector>

namespace {

struct RsIPoint {
    int32_t x;
    int32_t y;
};

struct RsISize {
    int32_t width;
    int32_t height;
};

struct RsIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct RsGraphiteRect {
    float vals[4];
};

struct RsCompactPlotState {
    uint32_t page_index;
    uint32_t plot_index;
    uint64_t last_use_token;
    int32_t flushes_since_last_used;
};

struct RsCompactionAction {
    uint8_t kind;
    bool free_data;
    uint32_t page_index;
    uint32_t plot_index;
};

struct RsU32Pair {
    uint32_t width;
    uint32_t height;
};

struct RsPathMaskBoundsResult {
    bool valid;
    RsIRect mask_bounds;
    RsISize mask_size;
    RsIPoint clipped_mask_origin;
};

struct RsTransformKeyWords {
    uint32_t words[4];
    uint32_t frac_bits;
};

struct RsClipKeyElementInput {
    uint32_t transform_type;
    RsGraphiteRect mapped_bounds;
    float sx;
    float sy;
    float kx;
    float ky;
    float tx;
    float ty;
    uint32_t op;
    uint16_t shape_key_size;
};

struct RsClipMaskKeyPlan {
    bool uses_path_key;
    bool has_packed_bounds;
    uint16_t total_key_size;
    uint32_t num_elements;
    RsIRect key_bounds;
    uint32_t element_headers[2][7];
    uint32_t packed_bounds[2];
};

struct RsTextAtlasConfig {
    RsISize argb_dimensions;
    int32_t max_texture_size;
};

struct RsGlyphAtlasPaddingSize {
    bool valid;
    int32_t padding;
    int32_t padded_width;
    int32_t padded_height;
};

struct RsGlyphInstanceData {
    uint16_t size_u;
    uint16_t size_v;
    uint16_t uv_u;
    uint16_t uv_v;
    float left;
    float top;
    uint16_t page_index;
    uint16_t flags;
    float strike_to_source_scale;
    float depth;
    uint32_t ssbo_index;
};

extern "C" {
uint64_t skia_rs_graphite_device_atlas_texture_pool_key(uint16_t width,
                                                        uint16_t height,
                                                        int32_t color_type,
                                                        uint16_t identifier);
uint32_t skia_rs_graphite_device_next_atlas_id();
uint32_t skia_rs_graphite_device_next_plot_id();
int32_t skia_rs_graphite_device_next_entry_id(int32_t entry_id);
void skia_rs_graphite_device_copy_atlas_pixels(uint8_t* dst,
                                               size_t dst_row_bytes,
                                               const uint8_t* src,
                                               size_t src_row_bytes,
                                               int32_t width,
                                               int32_t height,
                                               size_t bytes_per_pixel,
                                               bool bgra_is_native);
RsIRect skia_rs_graphite_device_aligned_dirty_rect(RsIRect dirty);
size_t skia_rs_graphite_device_plot_data_offset(int32_t local_x,
                                                int32_t local_y,
                                                int32_t plot_width,
                                                size_t bpp);
bool skia_rs_graphite_device_token_in_interval(uint64_t token, uint64_t start, uint64_t end);
size_t skia_rs_graphite_device_plan_atlas_compaction(
        const RsCompactPlotState* plots_ptr,
        const size_t* page_counts_ptr,
        size_t num_active_pages,
        uint32_t num_plots_per_page,
        uint64_t prev_flush_token,
        uint64_t start_token_for_next_flush,
        int32_t flushes_since_last_use,
        int32_t* out_new_flushes_since_last_use,
        RsCompactionAction* out_actions,
        size_t out_cap);
RsU32Pair skia_rs_graphite_device_compute_path_atlas_dimensions(
        uint32_t requested_width,
        uint32_t requested_height,
        int32_t max_path_atlas_texture_size,
        int32_t max_texture_size);
RsPathMaskBoundsResult skia_rs_graphite_device_compute_path_mask_bounds(
        RsGraphiteRect transformed_shape_bounds,
        RsIRect scissor);
bool skia_rs_graphite_device_is_small_raster_path(RsIRect mask_bounds);
RsTransformKeyWords skia_rs_graphite_device_encode_transform_key(
        float sx,
        float sy,
        float kx,
        float ky,
        float tx,
        float ty,
        bool ignore_frac_translate);
size_t skia_rs_graphite_device_build_path_mask_key_header(
        RsIPoint mask_origin,
        RsISize mask_size,
        float sx,
        float sy,
        float kx,
        float ky,
        float tx,
        float ty,
        uint32_t stroke_style,
        uint32_t cap,
        uint32_t join,
        float stroke_width,
        float stroke_miter,
        bool ignore_frac_translate,
        uint32_t* out_words,
        size_t out_cap);
RsClipMaskKeyPlan skia_rs_graphite_device_plan_clip_mask_key(
        const RsClipKeyElementInput* elements_ptr,
        size_t elements_len,
        RsIRect mask_device_bounds,
        bool include_bounds,
        bool ignore_frac_translate);
bool skia_rs_graphite_device_is_suitable_for_compute_atlasing(
        uint32_t atlas_width,
        uint32_t atlas_height,
        RsGraphiteRect transformed_shape_bounds,
        RsGraphiteRect clip_bounds);
RsTextAtlasConfig skia_rs_graphite_device_text_atlas_config_new(int32_t max_texture_size,
                                                                size_t max_bytes);
RsISize skia_rs_graphite_device_text_atlas_config_atlas_dimensions(RsTextAtlasConfig cfg,
                                                                   int32_t mask_format);
RsISize skia_rs_graphite_device_text_atlas_config_plot_dimensions(RsTextAtlasConfig cfg,
                                                                  int32_t mask_format);
bool skia_rs_graphite_device_allow_text_multitexturing(bool allow_multiple_atlas_textures,
                                                       bool float_is_32_bits,
                                                       bool integer_support);
int32_t skia_rs_graphite_device_resolve_mask_format(int32_t format, bool rgb565_supported);
RsGlyphAtlasPaddingSize skia_rs_graphite_device_compute_glyph_atlas_padding_and_size(
        int32_t src_padding,
        bool is_sdf,
        int32_t glyph_width,
        int32_t glyph_height);
bool skia_rs_graphite_device_pack_glyph_image(const uint8_t* src,
                                              size_t glyph_width,
                                              size_t glyph_height,
                                              size_t src_row_bytes,
                                              uint8_t glyph_mask_format,
                                              int32_t expected_mask_format,
                                              uint8_t* dst,
                                              size_t dst_row_bytes,
                                              bool bgra_is_native);
RsGlyphInstanceData skia_rs_graphite_device_pack_glyph_instance(uint16_t uv0,
                                                                uint16_t uv1,
                                                                uint16_t uv2,
                                                                uint16_t uv3,
                                                                float left,
                                                                float top,
                                                                uint16_t flags,
                                                                uint32_t ssbo_index,
                                                                float depth);
}

inline RsIRect to_rs_irect(SkIRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkIRect from_rs_irect(RsIRect r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
inline RsGraphiteRect to_rs_grect(const skgpu::graphite::Rect& r) {
    RsGraphiteRect out;
    r.vals().store(out.vals);
    return out;
}

}  // namespace

using namespace skia_private;

namespace skgpu::graphite {

// ============================================================================
// AtlasProvider.cpp
// ============================================================================

static bool use_clip_atlas(const Recorder* recorder) {
    return recorder->priv().rendererProvider()->pathRendererStrategy() ==
           PathRendererStrategy::kRasterAtlas;
}

AtlasProvider::AtlasProvider(Recorder* recorder)
        : fTextAtlasManager(std::make_unique<TextAtlasManager>(recorder))
        , fRasterPathAtlas(std::make_unique<RasterPathAtlas>(recorder))
        , fClipAtlasManager(use_clip_atlas(recorder) ? std::make_unique<ClipAtlasManager>(recorder)
                                                     : nullptr)
#if defined(SK_ENABLE_SPARSE_STRIPS)
        , fAlphaAtlasManager(std::make_unique<AlphaAtlasManager>(recorder))
#endif
{}

AtlasProvider::~AtlasProvider() = default;

std::unique_ptr<ComputePathAtlas> AtlasProvider::createComputePathAtlas(Recorder* recorder) const {
    if (recorder->priv().caps()->computeSupport()) {
        return ComputePathAtlas::CreateDefault(recorder);
    }
    return nullptr;
}

RasterPathAtlas* AtlasProvider::getRasterPathAtlas() const { return fRasterPathAtlas.get(); }

ClipAtlasManager* AtlasProvider::getClipAtlasManager() const { return fClipAtlasManager.get(); }

sk_sp<TextureProxy> AtlasProvider::getAtlasTexture(Recorder* recorder,
                                                   uint16_t width,
                                                   uint16_t height,
                                                   SkColorType colorType,
                                                   uint16_t identifier,
                                                   bool requireStorageUsage) {
    uint64_t key = skia_rs_graphite_device_atlas_texture_pool_key(
            width, height, static_cast<int32_t>(colorType), identifier);
    auto iter = fTexturePool.find(key);
    if (iter != fTexturePool.end()) {
        return iter->second;
    }

    const Caps* caps = recorder->priv().caps();
    auto textureInfo = requireStorageUsage
                               ? caps->getDefaultStorageTextureInfo(colorType)
                               : caps->getDefaultSampledTextureInfo(colorType,
                                                                    Mipmapped::kNo,
                                                                    recorder->priv().isProtected(),
                                                                    Renderable::kNo);
    sk_sp<TextureProxy> proxy = TextureProxy::Make(caps,
                                                   recorder->priv().resourceProvider(),
                                                   SkISize::Make((int32_t)width, (int32_t)height),
                                                   textureInfo,
                                                   Budgeted::kYes,
                                                   "AtlasProviderTexture");
    if (!proxy) {
        return nullptr;
    }

    fTexturePool[key] = proxy;
    return proxy;
}

void AtlasProvider::freeGpuResources() {
    fTextAtlasManager->freeGpuResources();
    if (fRasterPathAtlas) {
        fRasterPathAtlas->freeGpuResources();
    }
    if (fClipAtlasManager) {
        fClipAtlasManager->freeGpuResources();
    }
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (fAlphaAtlasManager) {
        fAlphaAtlasManager->freeGpuResources();
    }
#endif
    fTexturePool.clear();
}

void AtlasProvider::recordUploads(DrawContext* dc) {
    if (!fTextAtlasManager->recordUploads(dc)) {
        SKIA_LOG_E("TextAtlasManager uploads have failed -- may see invalid results.");
    }

    if (fRasterPathAtlas) {
        fRasterPathAtlas->recordUploads(dc);
    }
    if (fClipAtlasManager) {
        fClipAtlasManager->recordUploads(dc);
    }
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (fAlphaAtlasManager) {
        fAlphaAtlasManager->recordUploads(dc);
    }
#endif
}

void AtlasProvider::compact() {
    fTextAtlasManager->compact();
    if (fRasterPathAtlas) {
        fRasterPathAtlas->compact();
    }
    if (fClipAtlasManager) {
        fClipAtlasManager->compact();
    }
}

void AtlasProvider::invalidateAtlases() {
    fTextAtlasManager->evictAtlases();
    if (fRasterPathAtlas) {
        fRasterPathAtlas->evictAtlases();
    }
    if (fClipAtlasManager) {
        fClipAtlasManager->evictAtlases();
    }
}

// ============================================================================
// DrawAtlas.cpp
// ============================================================================

namespace {

void copy_pixels(std::byte* dst, size_t dstRowBytes, const std::byte* src, size_t srcRowBytes,
                 SkISize size, size_t bytesPerPixel) {
    SkASSERT(src);
    constexpr bool kBGRAIsNative = kN32_SkColorType == kBGRA_8888_SkColorType;
    skia_rs_graphite_device_copy_atlas_pixels(
            reinterpret_cast<uint8_t*>(dst),
            dstRowBytes,
            reinterpret_cast<const uint8_t*>(src),
            srcRowBytes,
            size.width(),
            size.height(),
            bytesPerPixel,
            kBGRAIsNative);
}

}  // namespace

#if defined(DUMP_ATLAS_DATA)
static const constexpr bool kDumpAtlasData = true;
#else
static const constexpr bool kDumpAtlasData = false;
#endif

#ifdef SK_DEBUG
void DrawAtlas::validate(const AtlasLocator& atlasLocator) const {
    int numPlotsX = fTextureWidth / fPlotWidth;
    int numPlotsY = fTextureHeight / fPlotHeight;

    int plotIndex = atlasLocator.plotIndex();
    auto topLeft = atlasLocator.topLeft();
    int plotX = topLeft.x() / fPlotWidth;
    int plotY = topLeft.y() / fPlotHeight;
    SkASSERT(plotIndex == (numPlotsY - plotY - 1) * numPlotsX + (numPlotsX - plotX - 1));
}
#endif

std::unique_ptr<DrawAtlas> DrawAtlas::Make(MaskFormat maskFormat,
                                           int width, int height,
                                           int plotWidth, int plotHeight,
                                           GenerationCounter* generationCounter,
                                           AllowMultitexturing allowMultitexturing,
                                           UseStorageTextures useStorageTextures,
                                           PlotEvictionCallback* evictor,
                                           std::string_view label) {
    std::unique_ptr<DrawAtlas> atlas(new DrawAtlas(maskFormat,
                                                   width, height,
                                                   plotWidth, plotHeight,
                                                   generationCounter,
                                                   allowMultitexturing,
                                                   useStorageTextures,
                                                   label));

    if (evictor != nullptr) {
        atlas->fEvictionCallbacks.emplace_back(evictor);
    }
    return atlas;
}

DrawAtlas::DrawAtlas(MaskFormat maskFormat,
                     int width, int height,
                     int plotWidth, int plotHeight,
                     GenerationCounter* generationCounter,
                     AllowMultitexturing allowMultitexturing,
                     UseStorageTextures useStorageTextures,
                     std::string_view label)
        : fMaskFormat(maskFormat)
        , fTextureWidth(width)
        , fTextureHeight(height)
        , fPlotWidth(plotWidth)
        , fPlotHeight(plotHeight)
        , fUseStorageTextures(useStorageTextures)
        , fLabel(label)
        , fAtlasID(skia_rs_graphite_device_next_atlas_id())
        , fGenerationCounter(generationCounter)
        , fAtlasGeneration(fGenerationCounter->next())
        , fPrevFlushToken(Token::InvalidToken())
        , fFlushesSinceLastUse(0)
        , fMaxPages(allowMultitexturing == AllowMultitexturing::kYes ? kMaxMultitexturePages : 1)
        , fNumActivePages(0) {
    int numPlotsX = width / plotWidth;
    int numPlotsY = height / plotHeight;
    SkASSERT(numPlotsX * numPlotsY <= kMaxPlots);
    SkASSERTF(fPlotWidth * numPlotsX == fTextureWidth,
              "Invalid DrawAtlas. Plot width: %d, texture width %d", fPlotWidth, fTextureWidth);
    SkASSERTF(fPlotHeight * numPlotsY == fTextureHeight,
              "Invalid DrawAtlas. Plot height: %d, texture height %d", fPlotHeight, fTextureHeight);

    fNumPlots = numPlotsX * numPlotsY;

    this->createPages(generationCounter);
}

inline void DrawAtlas::processEvictionAndResetRects(Plot* plot, bool freeData) {
    if (!plot->isEmpty()) {
        const PlotLocator& plotLocator = plot->plotLocator();
        for (PlotEvictionCallback* evictor : fEvictionCallbacks) {
            evictor->evict(plotLocator);
        }
        fAtlasGeneration = fGenerationCounter->next();
    }

    plot->recycle(freeData);
}

inline void DrawAtlas::updatePlot(Plot* plot, AtlasLocator* atlasLocator) {
    int pageIdx = plot->pageIndex();
    this->makeMRU(plot, pageIdx);

    atlasLocator->updatePlotLocator(plot->plotLocator());
    SkDEBUGCODE(this->validate(*atlasLocator);)
}

bool DrawAtlas::addRectToPage(unsigned int pageIdx, int width, int height,
                              AtlasLocator* atlasLocator) {
    SkASSERT(fProxies[pageIdx]);

    PlotList::Iter plotIter;
    plotIter.init(fPages[pageIdx].fPlotList, PlotList::Iter::kHead_IterStart);

    for (Plot* plot = plotIter.get(); plot; plot = plotIter.next()) {
        if (plot->addRect(width, height, atlasLocator)) {
            this->updatePlot(plot, atlasLocator);
            return true;
        }
    }

    return false;
}

bool DrawAtlas::recordUploads(DrawContext* dc, Recorder* recorder) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const SkColorType maskCT = MaskFormatToColorType(fMaskFormat);
    const SkColorInfo colorInfo(maskCT, kUnknown_SkAlphaType, nullptr);
    for (uint32_t pageIdx = 0; pageIdx < fNumActivePages; ++pageIdx) {
        PlotList::Iter plotIter;
        plotIter.init(fPages[pageIdx].fPlotList, PlotList::Iter::kHead_IterStart);

        Swizzle readSwizzle = ReadSwizzleForColorType(maskCT, fProxies[pageIdx]->format());
        TextureProxyView view{fProxies[pageIdx], readSwizzle};
        for (Plot* plot = plotIter.get(); plot; plot = plotIter.next()) {
            if (plot->needsUpload()) {
                const void* dataPtr;
                SkIRect dstRect;
                std::tie(dataPtr, dstRect) = plot->prepareForUpload();
                if (dstRect.isEmpty()) {
                    continue;
                }

                MipLevel level{dataPtr, plot->rowBytes()};
                const UploadSource uploadSource = UploadSource::Make(
                        recorder->priv().caps(), view, colorInfo, colorInfo,
                        SkSpan(&level, 1), dstRect);
                if (!dc->recordUpload(recorder, uploadSource)) {
                    return false;
                }
            }
        }
    }
    return true;
}

DrawAtlas::ErrorCode DrawAtlas::addRect(Recorder* recorder,
                                        int width, int height,
                                        AtlasLocator* atlasLocator) {
    if (width > fPlotWidth || height > fPlotHeight || width < 0 || height < 0) {
        return ErrorCode::kError;
    }

    if (width == 0 || height == 0) {
        if (fNumActivePages == 0) {
            this->activateNewPage(recorder);
        }
        atlasLocator->updateRect(SkIRect::MakeEmpty());
        atlasLocator->updatePlotLocator(fPages[0].fPlotList.head()->plotLocator());
        return ErrorCode::kSucceeded;
    }

    for (unsigned int pageIdx = 0; pageIdx < fNumActivePages; ++pageIdx) {
        if (this->addRectToPage(pageIdx, width, height, atlasLocator)) {
            return ErrorCode::kSucceeded;
        }
    }

    if (fNumActivePages == this->maxPages()) {
        for (unsigned int pageIdx = 0; pageIdx < fNumActivePages; ++pageIdx) {
            Plot* plot = fPages[pageIdx].fPlotList.tail();
            SkASSERT(plot);
            if (plot->lastUseToken() < recorder->priv().tokenTracker()->nextFlushToken()) {
                this->processEvictionAndResetRects(plot, /*freeData=*/false);
                SkDEBUGCODE(bool verify = )plot->addRect(width, height, atlasLocator);
                SkASSERT(verify);
                this->updatePlot(plot, atlasLocator);
                return ErrorCode::kSucceeded;
            }
        }
    } else {
        if (!this->activateNewPage(recorder)) {
            return ErrorCode::kError;
        }

        if (this->addRectToPage(fNumActivePages - 1, width, height, atlasLocator)) {
            return ErrorCode::kSucceeded;
        } else {
            return ErrorCode::kError;
        }
    }

    if (!fNumActivePages) {
        return ErrorCode::kError;
    }

    return ErrorCode::kTryAgain;
}

DrawAtlas::ErrorCode DrawAtlas::addToAtlas(Recorder* recorder,
                                           int width, int height, const void* image,
                                           AtlasLocator* atlasLocator) {
    ErrorCode ec = this->addRect(recorder, width, height, atlasLocator);
    if (ec == ErrorCode::kSucceeded) {
        Plot* plot = this->findPlot(*atlasLocator);
        plot->copySubImage(*atlasLocator, image);
    }

    return ec;
}

SkPixmap DrawAtlas::prepForRender(const AtlasLocator& locator,
                                  int padding,
                                  std::optional<SkColor> initialColor) {
    Plot* plot = this->findPlot(locator);
    return plot->prepForRender(locator, padding, initialColor);
}

void DrawAtlas::compact(Token startTokenForNextFlush) {
    if (fNumActivePages < 1) {
        fPrevFlushToken = startTokenForNextFlush;
        return;
    }

    std::vector<RsCompactPlotState> plotStates;
    plotStates.reserve(fNumActivePages * fNumPlots);
    size_t pageCounts[kMaxMultitexturePages] = {};

    PlotList::Iter plotIter;
    for (uint32_t pageIndex = 0; pageIndex < fNumActivePages; ++pageIndex) {
        plotIter.init(fPages[pageIndex].fPlotList, PlotList::Iter::kHead_IterStart);
        size_t count = 0;
        while (Plot* plot = plotIter.get()) {
            plotStates.push_back({pageIndex,
                                  plot->plotLocator().plotIndex(),
                                  plot->lastUseToken().value(),
                                  plot->flushesSinceLastUsed()});
            ++count;
            plotIter.next();
        }
        pageCounts[pageIndex] = count;
    }

    int32_t newFlushesSinceLastUse = fFlushesSinceLastUse;
    RsCompactionAction actionsBuf[128];
    size_t numActions = skia_rs_graphite_device_plan_atlas_compaction(
            plotStates.data(),
            pageCounts,
            fNumActivePages,
            fNumPlots,
            fPrevFlushToken.value(),
            startTokenForNextFlush.value(),
            fFlushesSinceLastUse,
            &newFlushesSinceLastUse,
            actionsBuf,
            std::size(actionsBuf));

    std::vector<RsCompactionAction> overflowActions;
    const RsCompactionAction* actions = actionsBuf;
    if (numActions > std::size(actionsBuf)) {
        overflowActions.resize(numActions);
        skia_rs_graphite_device_plan_atlas_compaction(
                plotStates.data(),
                pageCounts,
                fNumActivePages,
                fNumPlots,
                fPrevFlushToken.value(),
                startTokenForNextFlush.value(),
                fFlushesSinceLastUse,
                &newFlushesSinceLastUse,
                overflowActions.data(),
                overflowActions.size());
        actions = overflowActions.data();
    }

    for (size_t i = 0; i < numActions; ++i) {
        const RsCompactionAction& act = actions[i];
        switch (act.kind) {
            case 0:  // ResetFlushesSinceLastUsed
                fPages[act.page_index].fPlotArray[act.plot_index]->resetFlushesSinceLastUsed();
                break;
            case 1:  // IncFlushesSinceLastUsed
                fPages[act.page_index].fPlotArray[act.plot_index]->incFlushesSinceLastUsed();
                break;
            case 2:  // EvictPlot
                this->processEvictionAndResetRects(
                        fPages[act.page_index].fPlotArray[act.plot_index].get(), act.free_data);
                break;
            case 3:  // DeactivateLastPage
                if constexpr (kDumpAtlasData) {
                    SkDebugf("delete %u\n", fNumActivePages - 1);
                }
                this->deactivateLastPage();
                break;
            default:
                break;
        }
    }

    fFlushesSinceLastUse = newFlushesSinceLastUse;
    fPrevFlushToken = startTokenForNextFlush;
}

bool DrawAtlas::createPages(GenerationCounter* generationCounter) {
    SkASSERT(SkIsPow2(fTextureWidth) && SkIsPow2(fTextureHeight));

    int numPlotsX = fTextureWidth / fPlotWidth;
    int numPlotsY = fTextureHeight / fPlotHeight;

    for (uint32_t i = 0; i < this->maxPages(); ++i) {
        fProxies[i] = nullptr;
        fPages[i].fPlotArray = std::make_unique<std::unique_ptr<Plot>[]>(numPlotsX * numPlotsY);

        auto* currPlot = fPages[i].fPlotArray.get();
        for (int y = numPlotsY - 1, r = 0; y >= 0; --y, ++r) {
            for (int x = numPlotsX - 1, c = 0; x >= 0; --x, ++c) {
                uint32_t plotIndex = r * numPlotsX + c;
                *currPlot = Plot::Make({static_cast<int>(i), x, y},
                                       plotIndex,
                                       {fPlotWidth, fPlotHeight},
                                       fMaskFormat);
                fPages[i].fPlotList.addToHead(currPlot->get());
                ++currPlot;
            }
        }
    }

    return true;
}

bool DrawAtlas::activateNewPage(Recorder* recorder) {
    SkASSERT(fNumActivePages < this->maxPages());
    SkASSERT(!fProxies[fNumActivePages]);

    auto ct = MaskFormatToColorType(fMaskFormat);

    const Caps* caps = recorder->priv().caps();
    auto textureInfo = fUseStorageTextures == UseStorageTextures::kYes
                               ? caps->getDefaultStorageTextureInfo(ct)
                               : caps->getDefaultSampledTextureInfo(ct,
                                                                    Mipmapped::kNo,
                                                                    recorder->priv().isProtected(),
                                                                    Renderable::kNo);
    fProxies[fNumActivePages] = TextureProxy::Make(caps,
                                                   recorder->priv().resourceProvider(),
                                                   {fTextureWidth, fTextureHeight},
                                                   textureInfo,
                                                   skgpu::Budgeted::kYes,
                                                   fLabel);
    if (!fProxies[fNumActivePages]) {
        return false;
    }

    if constexpr (kDumpAtlasData) {
        SkDebugf("activated page#: %u\n", fNumActivePages);
    }

    ++fNumActivePages;
    return true;
}

inline void DrawAtlas::deactivateLastPage() {
    SkASSERT(fNumActivePages);

    uint32_t lastPageIndex = fNumActivePages - 1;

    int numPlotsX = fTextureWidth / fPlotWidth;
    int numPlotsY = fTextureHeight / fPlotHeight;

    fPages[lastPageIndex].fPlotList.reset();
    for (int r = 0; r < numPlotsY; ++r) {
        for (int c = 0; c < numPlotsX; ++c) {
            uint32_t plotIndex = r * numPlotsX + c;

            Plot* currPlot = fPages[lastPageIndex].fPlotArray[plotIndex].get();
            this->processEvictionAndResetRects(currPlot, /*freeData=*/true);
            currPlot->resetFlushesSinceLastUsed();

            SkDEBUGCODE(currPlot->resetListPtrs());
            fPages[lastPageIndex].fPlotList.addToHead(currPlot);
        }
    }

    fProxies[lastPageIndex].reset();
    --fNumActivePages;
}

void DrawAtlas::markUsedPlotsAsFull() {
    PlotList::Iter plotIter;
    for (uint32_t pageIndex = 0; pageIndex < fNumActivePages; ++pageIndex) {
        plotIter.init(fPages[pageIndex].fPlotList, PlotList::Iter::kHead_IterStart);
        while (Plot* plot = plotIter.get()) {
            plot->markFullIfUsed();
            plotIter.next();
        }
    }
}

void DrawAtlas::freeGpuResources(Token token) {
    PlotList::Iter plotIter;
    for (int pageIndex = (int)(fNumActivePages) - 1; pageIndex >= 0; --pageIndex) {
        const Page& currPage = fPages[pageIndex];
        plotIter.init(currPage.fPlotList, PlotList::Iter::kHead_IterStart);
        while (Plot* plot = plotIter.get()) {
            if (skia_rs_graphite_device_token_in_interval(
                        plot->lastUseToken().value(), fPrevFlushToken.value(), token.value())) {
                return;
            }
            plotIter.next();
        }
        this->deactivateLastPage();
    }
}

void DrawAtlas::evictAllPlots() {
    PlotList::Iter plotIter;
    for (uint32_t pageIndex = 0; pageIndex < fNumActivePages; ++pageIndex) {
        plotIter.init(fPages[pageIndex].fPlotList, PlotList::Iter::kHead_IterStart);
        while (Plot* plot = plotIter.get()) {
            this->processEvictionAndResetRects(plot, /*freeData=*/true);
            plotIter.next();
        }
    }
}

#if defined(GPU_TEST_UTILS)
int DrawAtlas::numAllocatedPlots() const {
    return this->iteratePlots([](const Plot* plot) {
        return plot->hasAllocation();
    });
}

int DrawAtlas::numNonEmptyPlots() const {
    return this->iteratePlots([](const Plot* plot) {
        return !plot->isEmpty();
    });
}
#endif

DrawAtlas::PlotID DrawAtlas::Plot::NextPlotID() {
    return static_cast<PlotID>(skia_rs_graphite_device_next_plot_id());
}

DrawAtlas::EntryID DrawAtlas::Plot::NextEntryID(DrawAtlas::EntryID entryID) {
    int32_t next = skia_rs_graphite_device_next_entry_id(static_cast<int32_t>(entryID));
    SkASSERT(static_cast<EntryID>(next) != EntryID::kInvalid);
    return static_cast<EntryID>(next);
}

DrawAtlas::Plot::Plot(PlotCoord plotCoord,
                      uint32_t plotIndex,
                      SkISize plotDimensions,
                      MaskFormat maskFormat)
        : fRectanizer(plotDimensions.width(), plotDimensions.height())
        , fLastUse(Token::InvalidToken())
        , fFlushesSinceLastUse(0)
        , fPlotID(NextPlotID())
        , fPrevEntryID(EntryID::kInvalid)
        , fPlotDimensions(plotDimensions)
        , fPlotIndex(plotIndex)
        , fPlotCoord(plotCoord)
        , fMaskFormat(maskFormat)
        , fDirtyRect(SkIRect::MakeEmpty())
        , fIsFull(false) {
    SkASSERT(((plotDimensions.width() * this->bpp()) & 0x3) == 0);
    SkASSERT(this->bpp() == 1 || this->bpp() == 2 || this->bpp() == 4);
}

DrawAtlas::Plot::~Plot() = default;

std::optional<DrawAtlas::Plot::AddResult> DrawAtlas::Plot::addRect(SkISize size,
                                                                   const std::byte* image) {
    auto entryOpt = this->makeEntry(size);
    if (!entryOpt.has_value()) {
        return std::nullopt;
    }
    const auto& [entryID, localPos] = entryOpt.value();
    SkIPoint absPos = localPos + this->topLeftInAtlas();

    if (image) {
        copy_pixels(this->dataAt(localPos), this->rowBytes(), image, size.width() * this->bpp(),
                    size, this->bpp());
    }

    SkIRect localRect = SkIRect::MakePtSize(localPos, size);
    fDirtyRect.join(localRect);

    return AddResult{entryID, absPos};
}

bool DrawAtlas::Plot::addRect(int width, int height, AtlasLocator* atlasLocator) {
    auto res = this->addRect({width, height}, nullptr);
    if (!res) {
        return false;
    }
    auto rect = SkIRect::MakePtSize(res->fPositionInAtlas, {width, height});
    atlasLocator->updateRect(rect);
    atlasLocator->updatePlotLocator(this->plotLocator());
    atlasLocator->updateRecord(Record(fPlotID, res->fEntryID));
    return true;
}

std::optional<SkIRect> DrawAtlas::Plot::entryAtlasRect(EntryID entryID) const {
    const Rect16* rect = fEntries.find(entryID);
    if (!rect) {
        return std::nullopt;
    }
    return SkIRect(*rect).makeOffset(this->topLeftInAtlas());
}

SkPixmap DrawAtlas::Plot::prepForRender(const AtlasLocator& al,
                                        int padding,
                                        std::optional<SkColor> initialColor) {
    Record r = al.record();
    if (r.fPlotID != PlotID::kInvalid && r.fEntryID != EntryID::kInvalid) {
        SkPixmap pixmap = this->entryPixmap(r.fEntryID, padding, initialColor);
        if (!pixmap.isEmpty()) {
            return pixmap;
        }
    }
    SkASSERT(padding >= 0);
    auto info = SkImageInfo::Make(
            al.dimensions(), MaskFormatToColorType(fMaskFormat), kOpaque_SkAlphaType);
    SkPixmap outerPM{info, this->dataAt(al.topLeft() - this->topLeftInAtlas()), this->rowBytes()};
    if (initialColor) {
#if defined(SK_DEBUG)
        if (*initialColor == 0) {
            SkDebugf("Plot Data: potential redudant clear of Plot to zero.");
        }
#endif
        outerPM.erase(*initialColor);
    }
    SkPixmap innerPM;
    SkIRect rect = SkIRect::MakeSize(outerPM.dimensions()).makeInset(padding, padding);
    SkAssertResult(outerPM.extractSubset(&innerPM, rect));
    return innerPM;
}

SkPixmap DrawAtlas::Plot::entryPixmap(EntryID entryID, int padding,
                                      std::optional<SkColor> clearColor) {
    const Rect16* rect = fEntries.find(entryID);
    if (!rect) {
        return SkPixmap();
    }
    SkIRect localRect = *rect;
    SkASSERT(padding >= 0);
    auto info = SkImageInfo::Make(
            localRect.size(), MaskFormatToColorType(fMaskFormat), kOpaque_SkAlphaType);
    SkPixmap outerPM{info, this->dataAt(localRect.topLeft()), this->rowBytes()};
    if (clearColor) {
#if defined(SK_DEBUG)
        if (*clearColor == 0) {
            SkDebugf("Plot Data: potential redudant clear of Plot to zero.");
        }
#endif
        outerPM.erase(*clearColor);
    }
    SkPixmap innerPM;
    SkIRect insetRect = SkIRect::MakeSize(outerPM.dimensions()).makeInset(padding, padding);
    SkAssertResult(outerPM.extractSubset(&innerPM, insetRect));
    return innerPM;
}

void DrawAtlas::Plot::copySubImage(const AtlasLocator& al, const void* image) {
    SkIPoint localPos = al.topLeft() - this->topLeftInAtlas();
    SkISize size = {al.width(), al.height()};
    copy_pixels(this->dataAt(localPos), this->rowBytes(),
                reinterpret_cast<const std::byte*>(image), size.width() * this->bpp(),
                size, this->bpp());
    SkIRect localRect = SkIRect::MakePtSize(localPos, size);
    fDirtyRect.join(localRect);
}

std::byte* DrawAtlas::Plot::dataAt(SkIPoint localAtlasPoint) {
    if (!fData) {
        fData = std::make_unique<std::byte[]>(this->bpp() * fPlotDimensions.area());
    }

    SkASSERT(localAtlasPoint.fX >= 0 && localAtlasPoint.fX < fPlotDimensions.width());
    SkASSERT(localAtlasPoint.fY >= 0 && localAtlasPoint.fY < fPlotDimensions.height());

    size_t offset = skia_rs_graphite_device_plot_data_offset(
            localAtlasPoint.fX, localAtlasPoint.fY, fPlotDimensions.width(), this->bpp());
    return fData.get() + offset;
}

std::pair<const void*, SkIRect> DrawAtlas::Plot::prepareForUpload() {
    SkASSERT(!fDirtyRect.isEmpty());
    if (!fData) {
        return {nullptr, {}};
    }
    SkIRect aligned = from_rs_irect(
            skia_rs_graphite_device_aligned_dirty_rect(to_rs_irect(fDirtyRect)));

    const std::byte* dataPtr = fData.get();
    dataPtr += this->rowBytes() * aligned.fTop;
    dataPtr += this->bpp() * aligned.fLeft;

    SkIRect offsetRect = aligned.makeOffset(this->topLeftInAtlas().fX, this->topLeftInAtlas().fY);

    fDirtyRect.setEmpty();
    fIsFull = false;

    return {dataPtr, offsetRect};
}

void DrawAtlas::Plot::recycle(bool freeData) {
    fEntries.reset();
    fRectanizer.reset();
    fPlotID = NextPlotID();
    fLastUse = Token::InvalidToken();
    fFlushesSinceLastUse = 0;
    fDirtyRect.setEmpty();
    fIsFull = false;
    if (freeData) {
        fData.reset();
    } else if (fData) {
        sk_bzero(fData.get(), this->rowBytes() * fPlotDimensions.height());
    }
}

// ============================================================================
// PathAtlas.cpp
// ============================================================================

PathAtlas::PathAtlas(Recorder* recorder, uint32_t requestedWidth, uint32_t requestedHeight)
        : fRecorder(recorder) {
    const Caps* caps = recorder->priv().caps();
    RsU32Pair dims = skia_rs_graphite_device_compute_path_atlas_dimensions(
            requestedWidth,
            requestedHeight,
            caps->maxPathAtlasTextureSize(),
            caps->maxTextureSize());
    fWidth = dims.width;
    fHeight = dims.height;
}

PathAtlas::~PathAtlas() = default;

std::pair<const Renderer*, std::optional<CoverageMaskShape>> PathAtlas::addShape(
        const Clip& clip,
        const Shape& shape,
        const Transform& localToDevice,
        const SkStrokeRec& style) {
    SkASSERT(!clip.isClippedOut());

    RsPathMaskBoundsResult res = skia_rs_graphite_device_compute_path_mask_bounds(
            to_rs_grect(clip.transformedShapeBounds()), to_rs_irect(clip.scissor()));
    SkASSERT(res.valid);
    if (!res.valid) {
        return std::make_pair(nullptr, std::nullopt);
    }

    SkIRect iMaskBounds = from_rs_irect(res.mask_bounds);

    CoverageMaskShape::MaskInfo maskInfo;
    maskInfo.fMaskSize = SkISize::Make(res.mask_size.width, res.mask_size.height);
    SkIVector clippedMaskOrigin = {res.clipped_mask_origin.x, res.clipped_mask_origin.y};
    sk_sp<TextureProxy> atlasProxy = this->onAddShape(shape,
                                                      localToDevice,
                                                      style,
                                                      iMaskBounds,
                                                      clippedMaskOrigin,
                                                      &maskInfo.fTextureOrigin);
    if (!atlasProxy) {
        return std::make_pair(nullptr, std::nullopt);
    }
    return std::make_pair(fRecorder->priv().rendererProvider()->coverageMask(),
                          CoverageMaskShape(shape,
                                            std::move(atlasProxy),
                                            SkM44::Translate(iMaskBounds.left(), iMaskBounds.top()),
                                            maskInfo));
}

PathAtlas::DrawAtlasMgr::DrawAtlasMgr(size_t width, size_t height,
                                      size_t plotWidth, size_t plotHeight,
                                      DrawAtlas::UseStorageTextures useStorageTextures,
                                      std::string_view label,
                                      const Caps* caps) {
    static constexpr auto kMaskFormat = MaskFormat::kA8;

    fDrawAtlas = DrawAtlas::Make(kMaskFormat,
                                 width, height,
                                 plotWidth, plotHeight,
                                 /*generationCounter=*/this,
                                 caps->allowMultipleAtlasTextures()
                                         ? DrawAtlas::AllowMultitexturing::kYes
                                         : DrawAtlas::AllowMultitexturing::kNo,
                                 useStorageTextures,
                                 /*evictor=*/this,
                                 label);
    SkASSERT(fDrawAtlas);
    fKeyLists.resize(fDrawAtlas->numPlots() * fDrawAtlas->maxPages());
    for (int i = 0; i < fKeyLists.size(); ++i) {
        fKeyLists[i].reset();
    }
}

sk_sp<TextureProxy> PathAtlas::DrawAtlasMgr::findOrCreateEntry(Recorder* recorder,
                                                               const Shape& shape,
                                                               const Transform& localToDevice,
                                                               const SkStrokeRec& strokeRec,
                                                               SkIRect maskBounds,
                                                               SkIPoint cacheMaskOrigin,
                                                               SkIPoint* outPos) {
    skgpu::UniqueKey maskKey = GeneratePathMaskKey(shape, localToDevice, strokeRec,
                                                   cacheMaskOrigin, maskBounds.size());
    DrawAtlas::AtlasLocator* cachedLocator = fShapeCache.find(maskKey);
    if (cachedLocator) {
        SkIPoint topLeft = cachedLocator->topLeft();
        *outPos = {topLeft.x() + kEntryPadding, topLeft.y() + kEntryPadding};
        fDrawAtlas->setLastUseToken(*cachedLocator,
                                    recorder->priv().tokenTracker()->nextFlushToken());
        return SK_UNSAFE_TODO(fDrawAtlas->getProxies()[cachedLocator->pageIndex()]);
    }

    DrawAtlas::AtlasLocator locator;
    sk_sp<TextureProxy> proxy = this->addToAtlas(recorder, shape, localToDevice, strokeRec,
                                                 maskBounds, outPos, &locator);
    if (!proxy) {
        return nullptr;
    }

    fShapeCache.set(maskKey, locator);
    uint32_t index = fDrawAtlas->getListIndex(locator.plotLocator());
    ShapeKeyEntry* keyEntry = new ShapeKeyEntry();
    keyEntry->fKey = maskKey;
    fKeyLists[index].addToTail(keyEntry);

    return proxy;
}

sk_sp<TextureProxy> PathAtlas::DrawAtlasMgr::addToAtlas(Recorder* recorder,
                                                        const Shape& shape,
                                                        const Transform& localToDevice,
                                                        const SkStrokeRec& strokeRec,
                                                        SkIRect maskBounds,
                                                        SkIPoint* outPos,
                                                        DrawAtlas::AtlasLocator* locator) {
    SkASSERT(!maskBounds.isEmpty());

    SkIRect iShapeBounds = SkIRect::MakeSize(maskBounds.size());
    SkIRect iAtlasBounds = iShapeBounds.makeOutset(kEntryPadding, kEntryPadding);

    DrawAtlas::ErrorCode errorCode = fDrawAtlas->addRect(recorder,
                                                         iAtlasBounds.width(),
                                                         iAtlasBounds.height(),
                                                         locator);
    if (errorCode != DrawAtlas::ErrorCode::kSucceeded) {
        return nullptr;
    }
    SkIPoint topLeft = locator->topLeft();
    *outPos = topLeft + SkIPoint{kEntryPadding, kEntryPadding};
    if (!this->onAddToAtlas(shape, localToDevice, strokeRec, maskBounds.topLeft(), *locator)) {
        return nullptr;
    }

    fDrawAtlas->setLastUseToken(*locator,
                                recorder->priv().tokenTracker()->nextFlushToken());

    return SK_UNSAFE_TODO(fDrawAtlas->getProxies()[locator->pageIndex()]);
}

bool PathAtlas::DrawAtlasMgr::recordUploads(DrawContext* dc, Recorder* recorder) {
    return fDrawAtlas->recordUploads(dc, recorder);
}

void PathAtlas::DrawAtlasMgr::evict(DrawAtlas::PlotLocator plotLocator) {
    uint32_t index = fDrawAtlas->getListIndex(plotLocator);
    ShapeKeyList::Iter iter;
    iter.init(fKeyLists[index], ShapeKeyList::Iter::kHead_IterStart);
    ShapeKeyEntry* currEntry;
    while ((currEntry = iter.get())) {
        iter.next();
        fShapeCache.remove(currEntry->fKey);
        fKeyLists[index].remove(currEntry);
        delete currEntry;
    }
}

void PathAtlas::DrawAtlasMgr::evictAll() {
    fDrawAtlas->evictAllPlots();
    SkASSERT(fShapeCache.empty());
}

void PathAtlas::DrawAtlasMgr::compact(Recorder* recorder) {
    fDrawAtlas->compact(recorder->priv().tokenTracker()->nextFlushToken());
}

void PathAtlas::DrawAtlasMgr::freeGpuResources(Recorder* recorder) {
    fDrawAtlas->freeGpuResources(recorder->priv().tokenTracker()->nextFlushToken());
}

// ============================================================================
// RasterPathAtlas.cpp
// ============================================================================

static constexpr uint32_t kDefaultAtlasDim = 2048;
static constexpr uint32_t kSmallPathPlotWidth = 512;
static constexpr uint32_t kSmallPathPlotHeight = 256;
static constexpr uint32_t kUncachedAtlasDim = 2048;

RasterPathAtlas::RasterPathAtlas(Recorder* recorder)
        : PathAtlas(recorder, kDefaultAtlasDim, kDefaultAtlasDim)
        , fCachedAtlasMgr(fWidth, fHeight,
                          /*plotWidth=*/fWidth / 2, /*plotHeight=*/fHeight / 2,
                          recorder->priv().caps())
        , fSmallPathAtlasMgr(std::max(fWidth, kSmallPathPlotWidth),
                             std::max(fHeight, kSmallPathPlotHeight),
                             kSmallPathPlotWidth, kSmallPathPlotHeight,
                             recorder->priv().caps())
        , fUncachedAtlasMgr(kUncachedAtlasDim, kUncachedAtlasDim,
                            /*plotWidth=*/kUncachedAtlasDim / 2, /*plotHeight=*/kUncachedAtlasDim / 2,
                            recorder->priv().caps()) {
    SkASSERT(recorder);
}

void RasterPathAtlas::recordUploads(DrawContext* dc) {
    fCachedAtlasMgr.recordUploads(dc, fRecorder);
    fSmallPathAtlasMgr.recordUploads(dc, fRecorder);
    fUncachedAtlasMgr.recordUploads(dc, fRecorder);
}

sk_sp<TextureProxy> RasterPathAtlas::onAddShape(const Shape& shape,
                                                const Transform& localToDevice,
                                                const SkStrokeRec& strokeRec,
                                                SkIRect maskBounds,
                                                SkIPoint cacheMaskOrigin,
                                                SkIPoint* outPos) {
    sk_sp<TextureProxy> proxy;

    if (!shape.isVolatilePath()) {
        if (skia_rs_graphite_device_is_small_raster_path(to_rs_irect(maskBounds))) {
            proxy = fSmallPathAtlasMgr.findOrCreateEntry(fRecorder,
                                                         shape,
                                                         localToDevice,
                                                         strokeRec,
                                                         maskBounds,
                                                         cacheMaskOrigin,
                                                         outPos);
        }
        if (!proxy) {
            proxy = fCachedAtlasMgr.findOrCreateEntry(fRecorder,
                                                      shape,
                                                      localToDevice,
                                                      strokeRec,
                                                      maskBounds,
                                                      cacheMaskOrigin,
                                                      outPos);
        }
    }

    if (!proxy) {
        DrawAtlas::AtlasLocator loc;
        proxy = fUncachedAtlasMgr.addToAtlas(fRecorder,
                                             shape,
                                             localToDevice,
                                             strokeRec,
                                             maskBounds,
                                             outPos,
                                             &loc);
    }
    if (proxy) {
        return proxy;
    }

    skgpu::UniqueKey maskKey = GeneratePathMaskKey(shape, localToDevice, strokeRec,
                                                   cacheMaskOrigin, maskBounds.size());
    struct PathDrawContext {
        SK_ONLY_STACK_ALLOCATABLE;

        const Shape& fShape;
        const Transform& fLocalToDevice;
        const SkStrokeRec& fStrokeRec;
        SkIRect fMaskBounds;
    } context = {shape, localToDevice, strokeRec, maskBounds};
    sk_sp<TextureProxy> cachedProxy = fRecorder->priv().proxyCache()->findOrCreateCachedProxy(
            fRecorder, maskKey, &context,
            [](const void* ctx) {
                const PathDrawContext* pdc = static_cast<const PathDrawContext*>(ctx);
                auto [bm, helper] = RasterMaskHelper::Allocate(
                        pdc->fMaskBounds.size(),
                        -pdc->fMaskBounds.topLeft(),
                        kEntryPadding);
                helper.drawShape(pdc->fShape, pdc->fLocalToDevice, pdc->fStrokeRec);
                bm.setImmutable();
                return bm;
            });

    *outPos = {kEntryPadding, kEntryPadding};
    return cachedProxy;
}

bool RasterPathAtlas::RasterAtlasMgr::onAddToAtlas(const Shape& shape,
                                                   const Transform& localToDevice,
                                                   const SkStrokeRec& strokeRec,
                                                   SkIVector transformedMaskOffset,
                                                   const DrawAtlas::AtlasLocator& locator) {
    SkPixmap pixmap = fDrawAtlas->prepForRender(locator, kEntryPadding);

    RasterMaskHelper helper(pixmap, -transformedMaskOffset);
    helper.drawShape(shape, localToDevice, strokeRec);

    return true;
}

// ============================================================================
// RasterPathUtils.cpp
// ============================================================================

std::tuple<SkBitmap, RasterMaskHelper> RasterMaskHelper::Allocate(SkISize size,
                                                                  SkIVector translation,
                                                                  int padding,
                                                                  SkAlpha initialAlpha) {
    SkASSERT(padding >= 0);
    SkASSERT(!size.isEmpty());

    SkISize paddedSize{size.width() + 2 * padding, size.height() + 2 * padding};
    SkBitmap bitmap;
    bitmap.allocPixels(SkImageInfo::MakeA8(paddedSize));
    SK_UNSAFE_TODO(memset(bitmap.getAddr(0, 0), initialAlpha, bitmap.computeByteSize()));

    const SkPixmap outerPM = bitmap.pixmap();
    SkPixmap innerPM;
    SkAssertResult(outerPM.extractSubset(&innerPM, SkIRect::MakePtSize({padding, padding}, size)));

    return std::make_tuple(std::move(bitmap), RasterMaskHelper{innerPM, translation});
}

RasterMaskHelper::RasterMaskHelper(SkPixmap pixmap, SkIVector translation)
        : fPixels{pixmap}
        , fRasterClip{SkIRect::MakeSize(pixmap.dimensions())} {
    SkASSERT(fPixels.addr());
    SkASSERT(!fPixels.info().dimensions().isEmpty());
    SkASSERT(pixmap.colorType() == kAlpha_8_SkColorType);

    fTranslate.fX = translation.fX;
    fTranslate.fY = translation.fY;
}

skcpu::Draw make_draw(const SkPixmap& pm, const SkRasterClip& rc, const SkMatrix& m) {
    skcpu::Draw draw;
    draw.fDst = pm;
    draw.fBlitterChooser = SkA8Blitter_Choose;
    draw.fCTM = &m;
    draw.fRC = &rc;
    return draw;
}

void RasterMaskHelper::drawShape(const Shape& shape,
                                 const Transform& localToDevice,
                                 const SkStrokeRec& strokeRec) {
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);
    paint.setAntiAlias(true);
    paint.setColor(SK_ColorWHITE);
    strokeRec.applyToPaint(&paint);

    SkMatrix translatedMatrix = SkMatrix(localToDevice);
    translatedMatrix.postTranslate(fTranslate.fX, fTranslate.fY);

    SkPath path = shape.asPath();
    if (path.isInverseFillType()) {
        path.toggleInverseFillType();
    }
    make_draw(fPixels, fRasterClip, translatedMatrix).drawPathCoverage(path, paint);
}

void RasterMaskHelper::drawClip(const Shape& shape, const Transform& localToDevice, uint8_t alpha) {
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);
    paint.setAntiAlias(true);
    paint.setColor(SkColorSetARGB(alpha, 0xFF, 0xFF, 0xFF));

    SkMatrix translatedMatrix = SkMatrix(localToDevice);
    translatedMatrix.postTranslate(fTranslate.fX, fTranslate.fY);

    SkPath path = shape.asPath();
    skcpu::Draw draw = make_draw(fPixels, fRasterClip, translatedMatrix);
    if (0xFF == alpha) {
        SkASSERT(0xFF == paint.getAlpha());
        draw.drawPathCoverage(path, paint);
    } else {
        draw.drawPath(path, paint, nullptr);
    }
}

uint32_t add_transform_key(skgpu::UniqueKey::Builder* builder,
                           int startIndex,
                           const Transform& transform) {
    SkMatrix mat = transform.matrix().asM33();
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    constexpr bool kIgnoreFrac = true;
#else
    constexpr bool kIgnoreFrac = false;
#endif
    RsTransformKeyWords kw = skia_rs_graphite_device_encode_transform_key(
            mat.get(SkMatrix::kMScaleX),
            mat.get(SkMatrix::kMScaleY),
            mat.get(SkMatrix::kMSkewX),
            mat.get(SkMatrix::kMSkewY),
            mat.get(SkMatrix::kMTransX),
            mat.get(SkMatrix::kMTransY),
            kIgnoreFrac);
    (*builder)[startIndex + 0] = kw.words[0];
    (*builder)[startIndex + 1] = kw.words[1];
    (*builder)[startIndex + 2] = kw.words[2];
    (*builder)[startIndex + 3] = kw.words[3];
    return kw.frac_bits;
}

skgpu::UniqueKey GeneratePathMaskKey(const Shape& shape,
                                     const Transform& transform,
                                     const SkStrokeRec& strokeRec,
                                     SkIPoint maskOrigin,
                                     SkISize maskSize) {
    skgpu::UniqueKey maskKey;
    {
        static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
        SkMatrix mat = transform.matrix().asM33();
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
        constexpr bool kIgnoreFrac = true;
#else
        constexpr bool kIgnoreFrac = false;
#endif
        uint32_t headerWords[10];
        size_t styleKeySize = skia_rs_graphite_device_build_path_mask_key_header(
                {maskOrigin.x(), maskOrigin.y()},
                {maskSize.width(), maskSize.height()},
                mat.get(SkMatrix::kMScaleX),
                mat.get(SkMatrix::kMScaleY),
                mat.get(SkMatrix::kMSkewX),
                mat.get(SkMatrix::kMSkewY),
                mat.get(SkMatrix::kMTransX),
                mat.get(SkMatrix::kMTransY),
                static_cast<uint32_t>(strokeRec.getStyle()),
                static_cast<uint32_t>(strokeRec.getCap()),
                static_cast<uint32_t>(strokeRec.getJoin()),
                strokeRec.getWidth(),
                strokeRec.getMiter(),
                kIgnoreFrac,
                headerWords,
                std::size(headerWords));
        skgpu::UniqueKey::Builder builder(
                &maskKey, kDomain, static_cast<uint16_t>(styleKeySize) + shape.keySize(),
                "Raster Path Mask");
        for (size_t i = 0; i < styleKeySize; ++i) {
            builder[i] = headerWords[i];
        }
        shape.writeKey(&builder[styleKeySize], /*includeInverted=*/false);
    }
    return maskKey;
}

skgpu::UniqueKey GenerateClipMaskKey(uint32_t stackRecordID,
                                     const ClipStack::ElementList* elementsForMask,
                                     SkIRect maskDeviceBounds,
                                     bool includeBounds,
                                     SkIRect* keyBounds,
                                     bool* usesPathKey) {
    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    constexpr bool kIgnoreFrac = true;
#else
    constexpr bool kIgnoreFrac = false;
#endif

    skgpu::UniqueKey maskKey;
    std::vector<RsClipKeyElementInput> inputs;
    inputs.reserve(elementsForMask->size());
    for (int i = 0; i < elementsForMask->size(); ++i) {
        const ClipStack::Element* element = (*elementsForMask)[i];
        SkMatrix mat = element->fLocalToDevice.matrix().asM33();
        Rect mappedBounds = element->fLocalToDevice.mapRect(element->fShape.bounds());
        inputs.push_back({static_cast<uint32_t>(element->fLocalToDevice.type()),
                          to_rs_grect(mappedBounds),
                          mat.get(SkMatrix::kMScaleX),
                          mat.get(SkMatrix::kMScaleY),
                          mat.get(SkMatrix::kMSkewX),
                          mat.get(SkMatrix::kMSkewY),
                          mat.get(SkMatrix::kMTransX),
                          mat.get(SkMatrix::kMTransY),
                          static_cast<uint32_t>(element->fOp),
                          static_cast<uint16_t>(element->fShape.keySize())});
    }

    RsClipMaskKeyPlan plan = skia_rs_graphite_device_plan_clip_mask_key(
            inputs.data(),
            inputs.size(),
            to_rs_irect(maskDeviceBounds),
            includeBounds,
            kIgnoreFrac);

    if (plan.uses_path_key) {
        static constexpr int kXformKeySize = 7;
        skgpu::UniqueKey::Builder builder(&maskKey, kDomain, plan.total_key_size, "Clip Path Mask");
        int elementKeyIndex = 0;
        for (uint32_t i = 0; i < plan.num_elements; ++i) {
            for (int w = 0; w < kXformKeySize; ++w) {
                builder[elementKeyIndex + w] = plan.element_headers[i][w];
            }
            const Shape& shape = (*elementsForMask)[i]->fShape;
            shape.writeKey(&builder[elementKeyIndex + kXformKeySize], /*includeInverted=*/true);
            elementKeyIndex += kXformKeySize + shape.keySize();
        }
        *keyBounds = from_rs_irect(plan.key_bounds);
        if (plan.has_packed_bounds) {
            builder[elementKeyIndex] = plan.packed_bounds[0];
            builder[elementKeyIndex + 1] = plan.packed_bounds[1];
        }
        *usesPathKey = true;
        return maskKey;
    }

    skgpu::UniqueKey::Builder builder(&maskKey, kDomain, 1, "Clip SaveRecord Mask");
    builder[0] = stackRecordID;
    *usesPathKey = false;
    *keyBounds = {};
    return maskKey;
}

// ============================================================================
// ComputePathAtlas.cpp
// ============================================================================

namespace {
constexpr uint16_t kComputeAtlasDim = 4096;
}  // namespace

ComputePathAtlas::ComputePathAtlas(Recorder* recorder)
    : PathAtlas(recorder, kComputeAtlasDim, kComputeAtlasDim)
    , fRectanizer(this->width(), this->height()) {}

bool ComputePathAtlas::initializeTextureIfNeeded() {
    if (!fTexture) {
        SkColorType targetCT = ComputeShaderCoverageMaskTargetFormat(fRecorder->priv().caps());
        fTexture = fRecorder->priv().getOrCreateAtlasProvider()->getAtlasTexture(
                fRecorder,
                this->width(),
                this->height(),
                targetCT,
                /*identifier=*/0,
                /*requireStorageUsage=*/true);
    }
    return fTexture != nullptr;
}

bool ComputePathAtlas::isSuitableForAtlasing(const Rect& transformedShapeBounds,
                                             const Rect& clipBounds) const {
    return skia_rs_graphite_device_is_suitable_for_compute_atlasing(
            this->width(),
            this->height(),
            to_rs_grect(transformedShapeBounds),
            to_rs_grect(clipBounds));
}

sk_sp<TextureProxy> ComputePathAtlas::addRect(SkISize maskSize, SkIPoint16* outPos) {
    SkASSERT(!maskSize.isEmpty());
    if (!this->initializeTextureIfNeeded()) {
        SKIA_LOG_E("Failed to instantiate an atlas texture");
        return nullptr;
    }
    if (!fRectanizer.addPaddedRect(maskSize.width(), maskSize.height(), kEntryPadding, outPos)) {
        return nullptr;
    }

    return fTexture;
}

void ComputePathAtlas::reset() {
    fRectanizer.reset();
    this->onReset();
}

std::unique_ptr<ComputePathAtlas> ComputePathAtlas::CreateDefault(Recorder* recorder) {
#ifdef SK_ENABLE_VELLO_SHADERS
    return std::make_unique<VelloComputePathAtlas>(recorder);
#else
    return nullptr;
#endif
}

// ============================================================================
// text/GlyphData.cpp
// ============================================================================

GlyphData::GlyphData(sk_sp<TextStrike> strike,
                     Recorder* recorder,
                     sktext::gpu::RendererData renderData)
        : fTextStrike{std::move(strike)}
        , fRenderData(recorder->priv().getOrCreateAtlasProvider()
                                     ->textAtlasManager()
                                     ->resolveRendererData(renderData)) {}

GlyphData::~GlyphData() = default;

Glyph GlyphData::makeGlyphFromID(SkPackedGlyphID id) {
    sktext::gpu::PackedGPUGlyphID gpuID{id,
                                        fRenderData.maskFormat,
                                        fRenderData.srcPadding,
                                        fRenderData.isSDF};
    return Glyph{fTextStrike->getGlyph(gpuID)};
}

std::tuple<bool, int> GlyphData::regenerateAtlas(int begin,
                                                 int end,
                                                 sktext::gpu::GlyphVector& glyphVector,
                                                 Recorder* recorder) {
    SkASSERT(glyphVector.hasBackendData());

    auto atlasManager = recorder->priv().getOrCreateAtlasProvider()->textAtlasManager();
    auto tokenTracker = recorder->priv().tokenTracker();

    unsigned int numActiveProxies;
    const sk_sp<TextureProxy>* proxies = atlasManager->getProxies(fRenderData.maskFormat,
                                                                  &numActiveProxies);
    if (!proxies) {
        SkDebugf("Could not allocate backing texture for atlas\n");
        return {false, 0};
    }

    uint64_t currentAtlasGen = atlasManager->atlasGeneration(fRenderData.maskFormat);

    if (fAtlasGeneration != currentAtlasGen) {
        fBulkUseUpdater.reset();

        SkBulkGlyphMetricsAndImages metricsAndImages{fTextStrike->strikeSpec()};

        int glyphsPlacedInAtlas = 0;
        bool success = true;
        SkSpan<const Glyph> glyphs = glyphVector.accessBackendGlyphs<Glyph>();
        for (int i = begin; i < end; i++) {
            const Glyph& glyph = glyphs[i];
            SkASSERT(glyph.entry().fKey.maskFormat() == fRenderData.maskFormat);
            SkASSERT(glyph.entry().fKey.padding() == fRenderData.srcPadding);
            SkASSERT(glyph.entry().fKey.isSDF() == fRenderData.isSDF);
            if (!atlasManager->hasGlyph(glyph.entry())) {
                const SkGlyph& skGlyph = *metricsAndImages.glyph(glyph.packedID());
                auto code = atlasManager->addGlyphToAtlas(skGlyph, &glyph.entry());
                if (code != DrawAtlas::ErrorCode::kSucceeded) {
                    success = code != DrawAtlas::ErrorCode::kError;
                    break;
                }
            }
            atlasManager->addGlyphToBulkAndSetUseToken(&fBulkUseUpdater,
                                                       glyph.entry(),
                                                       tokenTracker->nextFlushToken());
            glyphsPlacedInAtlas++;
        }

        if (success && begin == 0 && glyphsPlacedInAtlas == glyphVector.glyphCount()) {
            fAtlasGeneration = atlasManager->atlasGeneration(fRenderData.maskFormat);
        }

        return {success, glyphsPlacedInAtlas};
    } else {
        if (end == glyphVector.glyphCount()) {
            atlasManager->setUseTokenBulk(
                    fBulkUseUpdater, tokenTracker->nextFlushToken(), fRenderData.maskFormat);
        }
        return {true, end - begin};
    }
}

namespace {
struct AtlasPt {
    uint16_t u;
    uint16_t v;
};
}  // namespace

void GlyphData::fillInstanceData(const sktext::gpu::VertexFiller& vf,
                                 SkSpan<const Glyph> glyphs,
                                 DrawWriter* dw,
                                 int offset,
                                 int count,
                                 unsigned short flags,
                                 uint32_t ssboIndex,
                                 SkScalar depth) const {
    auto quadData = [&]() {
        return SkMakeZip(glyphs.subspan(offset, count), vf.topLefts().subspan(offset, count));
    };

    DrawWriter::Instances instances{*dw, {}, {}, 4};
    instances.reserve(count);
    for (auto [glyph, leftTop] : quadData()) {
        auto [al, at, ar, ab] = glyph.entry().fAtlasLocator.getUVs();
        RsGlyphInstanceData inst = skia_rs_graphite_device_pack_glyph_instance(
                al, at, ar, ab, leftTop.x(), leftTop.y(), flags, ssboIndex, depth);
        instances.append(1) << AtlasPt{inst.size_u, inst.size_v}
                            << AtlasPt{inst.uv_u, inst.uv_v}
                            << SkV2{inst.left, inst.top}
                            << inst.page_index << inst.flags
                            << inst.strike_to_source_scale
                            << inst.depth << inst.ssbo_index;
    }
}

// ============================================================================
// text/TextAtlasManager.cpp
// ============================================================================

using AtlasConfig = TextAtlasManager::AtlasConfig;

AtlasConfig::AtlasConfig(int maxTextureSize, size_t maxBytes) {
    RsTextAtlasConfig cfg =
            skia_rs_graphite_device_text_atlas_config_new(maxTextureSize, maxBytes);
    fARGBDimensions.set(cfg.argb_dimensions.width, cfg.argb_dimensions.height);
    fMaxTextureSize = cfg.max_texture_size;
}

SkISize AtlasConfig::atlasDimensions(MaskFormat type) const {
    RsTextAtlasConfig cfg = {{fARGBDimensions.width(), fARGBDimensions.height()}, fMaxTextureSize};
    RsISize sz = skia_rs_graphite_device_text_atlas_config_atlas_dimensions(
            cfg, static_cast<int32_t>(type));
    return {sz.width, sz.height};
}

SkISize AtlasConfig::plotDimensions(MaskFormat type) const {
    RsTextAtlasConfig cfg = {{fARGBDimensions.width(), fARGBDimensions.height()}, fMaxTextureSize};
    RsISize sz = skia_rs_graphite_device_text_atlas_config_plot_dimensions(
            cfg, static_cast<int32_t>(type));
    return {sz.width, sz.height};
}

TextAtlasManager::TextAtlasManager(Recorder* recorder)
        : fRecorder(recorder)
        , fSupportBilerpAtlas{recorder->priv().caps()->supportBilerpFromGlyphAtlas()}
        , fAtlasConfig{recorder->priv().caps()->maxTextureSize(),
                       recorder->priv().caps()->glyphCacheTextureMaximumBytes()} {
    bool allowMulti = skia_rs_graphite_device_allow_text_multitexturing(
            recorder->priv().caps()->allowMultipleAtlasTextures(),
            recorder->priv().caps()->shaderCaps()->fFloatIs32Bits,
            recorder->priv().caps()->shaderCaps()->fIntegerSupport);
    fAllowMultitexturing = allowMulti ? DrawAtlas::AllowMultitexturing::kYes
                                      : DrawAtlas::AllowMultitexturing::kNo;
}

TextAtlasManager::~TextAtlasManager() = default;

void TextAtlasManager::freeGpuResources() {
    auto tokenTracker = fRecorder->priv().tokenTracker();
    for (int i = 0; i < kMaskFormatCount; ++i) {
        if (fAtlases[i]) {
            fAtlases[i]->freeGpuResources(tokenTracker->nextFlushToken());
        }
    }
}

bool TextAtlasManager::hasGlyph(const GlyphEntry& glyph) {
    return this->getAtlas(glyph.fKey.maskFormat())->hasID(glyph.fAtlasLocator.plotLocator());
}

MaskFormat TextAtlasManager::resolveMaskFormat(MaskFormat format) const {
    bool rgb565Supported = fRecorder->priv()
                                   .caps()
                                   ->getDefaultSampledTextureInfo(kRGB_565_SkColorType,
                                                                  Mipmapped::kNo,
                                                                  Protected::kNo,
                                                                  Renderable::kNo)
                                   .isValid();
    return static_cast<MaskFormat>(skia_rs_graphite_device_resolve_mask_format(
            static_cast<int32_t>(format), rgb565Supported));
}

DrawAtlas::ErrorCode TextAtlasManager::addGlyphToAtlas(const SkGlyph& skGlyph, GlyphEntry* glyph) {
    if (skGlyph.image() == nullptr) {
        return DrawAtlas::ErrorCode::kError;
    }
    SkASSERT(glyph != nullptr);

    const int srcPadding = glyph->fKey.padding();

#if !defined(SK_DISABLE_SDF_TEXT)
    SkDEBUGCODE(const bool skGlyphIsSDF = skGlyph.maskFormat() == SkMask::Format::kSDF_Format;)
    SkASSERT(0 <= srcPadding && srcPadding <= SK_DistanceFieldInset);
    SkASSERT(skGlyphIsSDF == glyph->fKey.isSDF());
#else
    SkASSERT(0 <= srcPadding);
    SkASSERT(!glyph->fKey.isSDF());
#endif

    const MaskFormat expectedMaskFormat = glyph->fKey.maskFormat();
    SkASSERT(expectedMaskFormat == this->resolveMaskFormat(glyph->fKey.maskFormat()));

    int bytesPerPixel = MaskFormatBytesPerPixel(expectedMaskFormat);

    RsGlyphAtlasPaddingSize padRes = skia_rs_graphite_device_compute_glyph_atlas_padding_and_size(
            srcPadding, glyph->fKey.isSDF(), skGlyph.width(), skGlyph.height());
    if (!padRes.valid) {
        return DrawAtlas::ErrorCode::kError;
    }

    const int padding = padRes.padding;
    const int width = padRes.padded_width;
    const int height = padRes.padded_height;

    SkASSERT_RELEASE(width > 2 * srcPadding && height > 2 * srcPadding);

    int rowBytes = width * bytesPerPixel;
    size_t size = height * rowBytes;

    SkAutoSMalloc<1024> storage(size);
    void* dataPtr = storage.get();
    if (padding > 0) {
        sk_bzero(dataPtr, size);
        dataPtr = (char*)(dataPtr) + rowBytes + bytesPerPixel;
    }

    constexpr bool kBGRAIsNative = kN32_SkColorType == kBGRA_8888_SkColorType;
    bool packed = skia_rs_graphite_device_pack_glyph_image(
            static_cast<const uint8_t*>(skGlyph.image()),
            static_cast<size_t>(skGlyph.width()),
            static_cast<size_t>(skGlyph.height()),
            static_cast<size_t>(skGlyph.rowBytes()),
            static_cast<uint8_t>(skGlyph.maskFormat()),
            static_cast<int32_t>(expectedMaskFormat),
            static_cast<uint8_t*>(dataPtr),
            static_cast<size_t>(rowBytes),
            kBGRAIsNative);
    SkASSERT(packed);
    (void)packed;

    DrawAtlas* atlas = this->getAtlas(expectedMaskFormat);
    auto errorCode = atlas->addToAtlas(fRecorder,
                                       width,
                                       height,
                                       storage.get(),
                                       &glyph->fAtlasLocator);

    if (errorCode == DrawAtlas::ErrorCode::kSucceeded) {
        glyph->fAtlasLocator.insetSrc(srcPadding);
    }

    return errorCode;
}

bool TextAtlasManager::recordUploads(DrawContext* dc) {
    for (int i = 0; i < skgpu::kMaskFormatCount; i++) {
        if (fAtlases[i] && !fAtlases[i]->recordUploads(dc, fRecorder)) {
            return false;
        }
    }

    return true;
}

void TextAtlasManager::addGlyphToBulkAndSetUseToken(DrawAtlas::BulkUsePlotUpdater* updater,
                                                    const GlyphEntry& glyph,
                                                    Token token) {
    if (updater->add(glyph.fAtlasLocator)) {
        this->getAtlas(glyph.fKey.maskFormat())->setLastUseToken(glyph.fAtlasLocator, token);
    }
}

void TextAtlasManager::setAtlasDimensionsToMinimum_ForTesting() {
    for (int i = 0; i < skgpu::kMaskFormatCount; i++) {
        fAtlases[i] = nullptr;
    }

    new (&fAtlasConfig) AtlasConfig{2048, 0};
}

bool TextAtlasManager::initAtlas(MaskFormat resolvedMaskFormat) {
    SkASSERT(resolvedMaskFormat == this->resolveMaskFormat(resolvedMaskFormat));

    int index = MaskFormatToAtlasIndex(resolvedMaskFormat);
    if (fAtlases[index] == nullptr) {
        SkISize atlasDimensions = fAtlasConfig.atlasDimensions(resolvedMaskFormat);
        SkISize plotDimensions = fAtlasConfig.plotDimensions(resolvedMaskFormat);
        fAtlases[index] = DrawAtlas::Make(resolvedMaskFormat,
                                          atlasDimensions.width(), atlasDimensions.height(),
                                          plotDimensions.width(), plotDimensions.height(),
                                          /*generationCounter=*/this,
                                          fAllowMultitexturing,
                                          DrawAtlas::UseStorageTextures::kNo,
                                          /*evictor=*/nullptr,
                                          /*label=*/"TextAtlas");
        if (!fAtlases[index]) {
            return false;
        }
    }
    return true;
}

void TextAtlasManager::compact() {
    auto tokenTracker = fRecorder->priv().tokenTracker();
    for (int i = 0; i < kMaskFormatCount; ++i) {
        if (fAtlases[i]) {
            fAtlases[i]->compact(tokenTracker->nextFlushToken());
        }
    }
}

// ============================================================================
// text/TextStrike.cpp
// ============================================================================

TextStrike::TextStrike(sktext::gpu::StrikeCache* strikeCache, const SkStrikeSpec& strikeSpec)
        : TextStrikeBase(strikeCache, strikeSpec) {}

sk_sp<TextStrike> TextStrike::GetOrCreate(sktext::gpu::StrikeCache* strikeCache,
                                          const SkStrikeSpec& strikeSpec) {
    auto existingStrike = Find(strikeCache, strikeSpec.descriptor());
    if (existingStrike) {
        return sk_ref_sp(static_cast<TextStrike*>(existingStrike.get()));
    }

    auto newStrike = sk_make_sp<TextStrike>(strikeCache, strikeSpec);
    Add(strikeCache, newStrike);
    return newStrike;
}

GlyphEntry* TextStrike::getGlyph(PackedGPUGlyphID packedGlyphID) {
    GlyphEntry* glyph = fCache.findOrNull(packedGlyphID);
    if (glyph == nullptr) {
        glyph = fAlloc.make<GlyphEntry>(packedGlyphID);
        fCache.set(glyph);
        this->addMemoryUsed(sizeof(GlyphEntry));
    }
    return glyph;
}

const sktext::gpu::PackedGPUGlyphID& TextStrike::HashTraits::GetKey(const GlyphEntry* glyph) {
    return glyph->fKey;
}

uint32_t TextStrike::HashTraits::Hash(PackedGPUGlyphID key) { return key.hash(); }

}  // namespace skgpu::graphite
