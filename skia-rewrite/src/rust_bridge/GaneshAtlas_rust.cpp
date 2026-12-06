/*
 * Safe Rust bridge for Phase 4A Module P4.11 (`skia-rs-ganesh-atlas-text`) — Atlas & SW Mask files:
 *   src/gpu/ganesh/GrAtlasTypes.cpp
 *   src/gpu/ganesh/GrDrawOpAtlas.cpp
 *   src/gpu/ganesh/GrDynamicAtlas.cpp
 *   src/gpu/ganesh/GrSWMaskHelper.cpp
 * (GN target :gpu)
 */
#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMath.h"
#include "include/private/SkTArray.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkBlitter_A8.h"
#include "src/core/SkIPoint16.h"
#include "src/core/SkMathPriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/MaskFormat.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAtlasTypes.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDrawOpAtlas.h"
#include "src/gpu/ganesh/GrDynamicAtlas.h"
#include "src/gpu/ganesh/GrOnFlushResourceProvider.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSWMaskHelper.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/geometry/GrShape.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/image/GrMippedBitmap.h"
#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <tuple>
#include <utility>
#include "src/rust_bridge/gen/skia_rs_ganesh_atlas_text.h"
namespace {
static_assert(sizeof(GrIRect16) == sizeof(IRect16));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkISize) == sizeof(ISize));
static_assert(sizeof(SkMatrix) == sizeof(Matrix));
#ifndef SKIA_RS_U_SkIRect_anonymous_to_sk_irect_IRect_b250f5
#define SKIA_RS_U_SkIRect_anonymous_to_sk_irect_IRect_b250f5
inline SkIRect to_sk_irect(IRect r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#endif
inline SkISize to_sk_isize(ISize s) { return SkISize::Make(s.width, s.height); }
inline ISize to_rs_isize(SkISize s) { return {s.fWidth, s.fHeight}; }
}  // namespace

// 1. GrAtlasTypes.cpp (GrPlot)
GrPlot::GrPlot(int pageIndex, int plotIndex, GrAtlasGenerationCounter* generationCounter, int offX, int offY,
               int width, int height, SkColorType colorType, size_t bpp) : fLastUpload(skgpu::Token::InvalidToken())
        , fLastUse(skgpu::Token::InvalidToken()), fFlushesSinceLastUse(0), fGenerationCounter(generationCounter)
        , fGenID(fGenerationCounter->next()), fPlotLocator(pageIndex, plotIndex, fGenID), fWidth(width)
        , fHeight(height), fX(offX), fY(offY), fRectanizer(width, height)
        , fOffset(SkIPoint16::Make(fX * fWidth, fY * fHeight)), fColorType(colorType), fBytesPerPixel(bpp)
#ifdef SK_DEBUG
        , fDirty(false), fUploadInFlight(false)
#endif
{
    SkASSERT(((width * fBytesPerPixel) & 0x3) == 0);
    SkASSERT(fBytesPerPixel != 3 && fBytesPerPixel <= 4);
    fDirtyRect.setEmpty();
}

GrPlot::~GrPlot() { sk_free(fData); }
bool GrPlot::addRect(int width, int height, GrAtlasLocator* atlasLocator) {
    SkASSERT(width <= fWidth && height <= fHeight);
    SkIPoint16 loc;
    if (!fRectanizer.addRect(width, height, &loc)) { return false; }
    GrIRect16 rect;
    skia_rs_ganesh_atlas_plot_join_dirty_and_offset(
            reinterpret_cast<IRect*>(&fDirtyRect), loc.fX, loc.fY, width, height, fOffset.fX,
            fOffset.fY, reinterpret_cast<IRect16*>(&rect));
    atlasLocator->updateRect(rect);
    SkDEBUGCODE(fDirty = true;)
    return true;
}

void* GrPlot::dataAt(SkIPoint atlasPoint) {
    if (!fData) { fData = reinterpret_cast<std::byte*>(sk_calloc_throw(this->rowBytes() * fHeight)); }
    size_t offset = 0;
    bool ok = skia_rs_ganesh_atlas_plot_data_byte_offset(atlasPoint.fX, atlasPoint.fY, fOffset.fX, fOffset.fY,
            fWidth, fHeight, fBytesPerPixel, &offset);
    SkASSERT(ok);
    (void)ok;
    return fData + offset;
}

bool GrPlot::addSubImage(int width, int height, const void* image, GrAtlasLocator* atlasLocator) {
    if (!this->addRect(width, height, atlasLocator)) { return false; }
    // Ensure backing buffer is allocated and retrieve offset
    void* dstPtr = this->dataAt(atlasLocator->topLeft());
    size_t dstOffset = static_cast<size_t>(reinterpret_cast<std::byte*>(dstPtr) - fData);
    size_t plotTotalBytes = this->rowBytes() * static_cast<size_t>(fHeight);
    size_t imageTotalBytes = static_cast<size_t>(width) * static_cast<size_t>(height) * fBytesPerPixel;
    constexpr bool kBGRAIsNative = kN32_SkColorType == kBGRA_8888_SkColorType;
    skia_rs_ganesh_atlas_plot_copy_sub_image(reinterpret_cast<uint8_t*>(fData), plotTotalBytes, dstOffset,
            this->rowBytes(), reinterpret_cast<const uint8_t*>(image), imageTotalBytes, width, height,
            fBytesPerPixel, kBGRAIsNative);
    return true;
}

std::pair<const void*, SkIRect> GrPlot::prepareForUpload() {
    if (!fData || fDirtyRect.isEmpty()) {
        return {nullptr, {}};
    }
    SkASSERT(fDirty);
    SkASSERT(!fUploadInFlight);
    SkDEBUGCODE(fUploadInFlight = true;)
    RsPlotUploadPrep prep;
    skia_rs_ganesh_atlas_plot_prepare_for_upload(
            fData != nullptr, reinterpret_cast<IRect*>(&fDirtyRect), fOffset.fX, fOffset.fY,
            fWidth, fBytesPerPixel, &prep);
    if (!prep.has_upload) {
        return {nullptr, {}};
    }
    return {fData + prep.data_byte_offset, to_sk_irect(prep.atlas_offset_rect)};
}

void GrPlot::resetRects(bool freeData) {
    fRectanizer.reset();
    fGenID = fGenerationCounter->next();
    fPlotLocator = GrPlotLocator(this->pageIndex(), this->plotIndex(), fGenID);
    fLastUpload = skgpu::Token::InvalidToken();
    fLastUse = skgpu::Token::InvalidToken();
    if (freeData) {
        sk_free(fData);
        fData = nullptr;
    } else if (fData) { sk_bzero(fData, this->rowBytes() * fHeight); }
    fDirtyRect.setEmpty();
    SkDEBUGCODE(fDirty = false;)
    SkDEBUGCODE(fUploadInFlight = false;)
}

// 2. GrDrawOpAtlas.cpp (GrDrawOpAtlas & GrDrawOpAtlasConfig)
#if defined(DUMP_ATLAS_DATA)
static const constexpr bool kDumpAtlasData = true;
#else
static const constexpr bool kDumpAtlasData = false;
#endif
#ifdef SK_DEBUG
void GrDrawOpAtlas::validate(const GrAtlasLocator& atlasLocator) const {
    auto topLeft = atlasLocator.topLeft();
    SkASSERT(skia_rs_ganesh_atlas_validate_locator(fTextureWidth, fTextureHeight, fPlotWidth, fPlotHeight,
            atlasLocator.plotIndex(), topLeft.x(), topLeft.y()));
}
#endif

void GrDrawOpAtlas::instantiate(GrOnFlushResourceProvider* onFlushResourceProvider) {
    (void)onFlushResourceProvider;
    for (uint32_t i = 0; i < fNumActivePages; ++i) {
        SkASSERT(fViews[i].proxy() && fViews[i].proxy()->isInstantiated());
    }
}

std::unique_ptr<GrDrawOpAtlas> GrDrawOpAtlas::Make(GrProxyProvider* proxyProvider, const GrBackendFormat& format,
                                                   SkColorType colorType, size_t bpp, int width, int height,
                                                   int plotWidth, int plotHeight,
                                                   GrAtlasGenerationCounter* generationCounter,
                                                   AllowMultitexturing allowMultitexturing,
                                                   GrPlotEvictionCallback* evictor, std::string_view label) {
    if (!format.isValid()) { return nullptr; }
    std::unique_ptr<GrDrawOpAtlas> atlas(new GrDrawOpAtlas(proxyProvider, format, colorType, bpp,
                                                           width, height, plotWidth, plotHeight, generationCounter,
                                                           allowMultitexturing, label));
    if (!atlas->createPages(proxyProvider, generationCounter) || !atlas->getViews()[0].proxy()) { return nullptr; }
    if (evictor != nullptr) { atlas->fEvictionCallbacks.emplace_back(evictor); }
    return atlas;
}

GrDrawOpAtlas::GrDrawOpAtlas(GrProxyProvider* proxyProvider, const GrBackendFormat& format, SkColorType colorType,
                             size_t bpp, int width, int height, int plotWidth, int plotHeight,
                             GrAtlasGenerationCounter* generationCounter, AllowMultitexturing allowMultitexturing,
                             std::string_view label) : fFormat(format), fColorType(colorType), fBytesPerPixel(bpp)
        , fTextureWidth(width), fTextureHeight(height), fPlotWidth(plotWidth), fPlotHeight(plotHeight)
        , fLabel(label), fGenerationCounter(generationCounter), fAtlasGeneration(fGenerationCounter->next())
        , fPrevFlushToken(skgpu::Token::InvalidToken()), fFlushesSinceLastUse(0)
        , fMaxPages(AllowMultitexturing::kYes == allowMultitexturing ? GrPlotLocator::kMaxMultitexturePages : 1)
        , fNumActivePages(0) {
    (void)proxyProvider;
    SkASSERT((width / plotWidth) * (height / plotHeight) <= GrPlotLocator::kMaxPlots);
    SkASSERT(fPlotWidth * (width / plotWidth) == fTextureWidth);
    SkASSERT(fPlotHeight * (height / plotHeight) == fTextureHeight);
    fNumPlots = skia_rs_ganesh_atlas_compute_num_plots(fTextureWidth, fTextureHeight, fPlotWidth, fPlotHeight);
}

inline void GrDrawOpAtlas::processEviction(GrPlotLocator plotLocator) {
    for (GrPlotEvictionCallback* evictor : fEvictionCallbacks) { evictor->evict(plotLocator); }
    fAtlasGeneration = fGenerationCounter->next();
}

bool GrDrawOpAtlas::uploadPlotToTexture(GrDeferredTextureUploadWritePixelsFn& writePixels, GrTextureProxy* proxy,
                                        GrPlot* plot) {
    SkASSERT(proxy && proxy->peekTexture());
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const void* dataPtr;
    SkIRect rect;
    std::tie(dataPtr, rect) = plot->prepareForUpload();
    if (!dataPtr || rect.isEmpty()) {
        plot->clearDirty();
        return true;
    }
    if (!writePixels(proxy, rect, SkColorTypeToGrColorType(fColorType), dataPtr, fBytesPerPixel * fPlotWidth)) {
        this->processEvictionAndResetRects(plot);
        return false;
    } else {
        plot->clearDirty();
        return true;
    }
}

inline bool GrDrawOpAtlas::updatePlot(GrDeferredUploadTarget* target, GrAtlasLocator* atlasLocator, GrPlot* plot) {
    uint32_t pageIdx = plot->pageIndex();
    if (pageIdx >= fNumActivePages) { return false; }
    this->makeMRU(plot, pageIdx);
    if (plot->lastUploadToken() < target->tokenTracker()->nextFlushToken()) {
        sk_sp<GrPlot> plotsp(SkRef(plot));
        GrTextureProxy* proxy = fViews[pageIdx].asTextureProxy();
        SkASSERT(proxy && proxy->isInstantiated());
        skgpu::Token lastUploadToken = target->addASAPUpload(
                [this, plotsp, proxy](GrDeferredTextureUploadWritePixelsFn& writePixels) {
                    return this->uploadPlotToTexture(writePixels, proxy, plotsp.get());
                });
        plot->setLastUploadToken(lastUploadToken);
    }
    atlasLocator->updatePlotLocator(plot->plotLocator());
    SkDEBUGCODE(this->validate(*atlasLocator);)
    return true;
}

bool GrDrawOpAtlas::uploadToPage(unsigned int pageIdx, GrDeferredUploadTarget* target, int width, int height,
                                 const void* image, GrAtlasLocator* atlasLocator) {
    SkASSERT(fViews[pageIdx].proxy() && fViews[pageIdx].proxy()->isInstantiated());
    GrPlotList::Iter plotIter;
    plotIter.init(fPages[pageIdx].fPlotList, GrPlotList::Iter::kHead_IterStart);
    for (GrPlot* plot = plotIter.get(); plot; plot = plotIter.next()) {
        SkASSERT(GrBackendFormatBytesPerPixel(fViews[pageIdx].proxy()->backendFormat()) == plot->bpp());
        if (plot->addSubImage(width, height, image, atlasLocator)) {
            return this->updatePlot(target, atlasLocator, plot);
        }
    }
    return false;
}

GrDrawOpAtlas::ErrorCode GrDrawOpAtlas::addToAtlas(GrResourceProvider* resourceProvider,
                                                   GrDeferredUploadTarget* target, int width, int height,
                                                   const void* image, GrAtlasLocator* atlasLocator) {
    if (width > fPlotWidth || height > fPlotHeight) { return ErrorCode::kError; }
    for (unsigned int pageIdx = 0; pageIdx < fNumActivePages; ++pageIdx) {
        if (this->uploadToPage(pageIdx, target, width, height, image, atlasLocator)) { return ErrorCode::kSucceeded; }
    }
    uint64_t tailTokens[GrPlotLocator::kMaxMultitexturePages] = {};
    for (uint32_t pageIdx = 0; pageIdx < fNumActivePages; ++pageIdx) {
        GrPlot* tail = fPages[pageIdx].fPlotList.tail();
        SkASSERT(tail);
        tailTokens[pageIdx] = tail->lastUseToken().value();
    }
    RsEvictionDecision decision;
    skia_rs_ganesh_atlas_select_eviction(fNumActivePages, this->maxPages(), tailTokens,
            target->tokenTracker()->nextFlushToken().value(), target->tokenTracker()->nextDrawToken().value(),
            &decision);
    switch (decision.kind) {
        case EvictionActionKind_Error: return ErrorCode::kError;
        case EvictionActionKind_ActivateNewPage: if (!this->activateNewPage(resourceProvider)) {
                return ErrorCode::kError;
            }
            if (this->uploadToPage(fNumActivePages - 1, target, width, height, image, atlasLocator)) {
                return ErrorCode::kSucceeded;
            }
            return ErrorCode::kError;
        case EvictionActionKind_EvictFlushed: {
            uint32_t pageIdx = decision.page_index;
            GrPlot* plot = fPages[pageIdx].fPlotList.tail();
            SkASSERT(plot);
            this->processEvictionAndResetRects(plot);
            SkASSERT(GrBackendFormatBytesPerPixel(fViews[pageIdx].proxy()->backendFormat()) == plot->bpp());
            SkDEBUGCODE(bool verify = )plot->addSubImage(width, height, image, atlasLocator);
            SkASSERT(verify);
            if (!this->updatePlot(target, atlasLocator, plot)) { return ErrorCode::kError; }
            return ErrorCode::kSucceeded;
        }
        case EvictionActionKind_TryAgain: return ErrorCode::kTryAgain;
        case EvictionActionKind_InlineUpload: {
            uint32_t pageIdx = decision.page_index;
            GrPlot* plot = fPages[pageIdx].fPlotList.tail();
            SkASSERT(plot);
            this->processEviction(plot->plotLocator());
            fPages[pageIdx].fPlotList.remove(plot);
            sk_sp<GrPlot>& newPlot = fPages[pageIdx].fPlotArray[plot->plotIndex()];
            newPlot = plot->clone();
            fPages[pageIdx].fPlotList.addToHead(newPlot.get());
            SkASSERT(GrBackendFormatBytesPerPixel(fViews[pageIdx].proxy()->backendFormat()) == newPlot->bpp());
            SkDEBUGCODE(bool verify = )newPlot->addSubImage(width, height, image, atlasLocator);
            SkASSERT(verify);
            sk_sp<GrPlot> plotsp(SkRef(newPlot.get()));
            GrTextureProxy* proxy = fViews[pageIdx].asTextureProxy();
            SkASSERT(proxy && proxy->isInstantiated());
            skgpu::Token lastUploadToken = target->addInlineUpload(
                    [this, plotsp, proxy](GrDeferredTextureUploadWritePixelsFn& writePixels) {
                        return this->uploadPlotToTexture(writePixels, proxy, plotsp.get());
                    });
            newPlot->setLastUploadToken(lastUploadToken);
            atlasLocator->updatePlotLocator(newPlot->plotLocator());
            SkDEBUGCODE(this->validate(*atlasLocator);)
            return ErrorCode::kSucceeded;
        }
    }
    return ErrorCode::kError;
}

void GrDrawOpAtlas::compact(skgpu::Token startTokenForNextFlush) {
    if (fNumActivePages < 1) {
        fPrevFlushToken = startTokenForNextFlush;
        return;
    }
    constexpr size_t kMaxTotalPlots = GrPlotLocator::kMaxMultitexturePages * GrPlotLocator::kMaxPlots;
    RsCompactPlotMeta metas[kMaxTotalPlots];
    size_t metaCount = 0;
    GrPlotList::Iter plotIter;
    for (uint32_t pageIndex = 0; pageIndex < fNumActivePages; ++pageIndex) {
        plotIter.init(fPages[pageIndex].fPlotList, GrPlotList::Iter::kHead_IterStart);
        while (GrPlot* plot = plotIter.get()) {
            metas[metaCount++] = RsCompactPlotMeta{
                    pageIndex, plot->plotIndex(), plot->lastUseToken().value(), plot->flushesSinceLastUsed(),
            };
            plotIter.next();
        }
    }
    constexpr size_t kMaxEvictions = 2 * GrPlotLocator::kMaxPlots;
    RsCompactEviction evictions[kMaxEvictions];
    size_t evictionCount = 0;
    int32_t newFlushesSinceLastUse = fFlushesSinceLastUse;
    bool deactivateLast = false;
    skia_rs_ganesh_atlas_compute_compaction(fNumActivePages, fNumPlots, fPrevFlushToken.value(),
            startTokenForNextFlush.value(), fFlushesSinceLastUse, metas, metaCount, evictions, kMaxEvictions,
            &evictionCount, &newFlushesSinceLastUse, &deactivateLast);
    // Sync updated per-plot flushesSinceLastUsed counters back onto GrPlot instances.
    for (size_t i = 0; i < metaCount; ++i) {
        GrPlot* plot = fPages[metas[i].page_index].fPlotArray[metas[i].plot_index].get();
        int cur = plot->flushesSinceLastUsed();
        int targetVal = metas[i].flushes_since_last_use;
        if (targetVal == 0) {
            plot->resetFlushesSinceLastUsed();
        } else if (targetVal == cur + 1) {
            plot->incFlushesSinceLastUsed();
        } else if (targetVal != cur) {
            plot->resetFlushesSinceLastUsed();
            for (int k = 0; k < targetVal; ++k) { plot->incFlushesSinceLastUsed(); }
        }
    }
    // Apply evictions in exact Rust-computed order.
    for (size_t i = 0; i < evictionCount; ++i) {
        GrPlot* plot = fPages[evictions[i].page_index].fPlotArray[evictions[i].plot_index].get();
        this->processEvictionAndResetRects(plot);
    }
    if (deactivateLast) {
        if constexpr (kDumpAtlasData) { SkDebugf("delete %u\n", fNumActivePages - 1); }
        this->deactivateLastPage();
    }
    fFlushesSinceLastUse = newFlushesSinceLastUse;
    fPrevFlushToken = startTokenForNextFlush;
}

bool GrDrawOpAtlas::createPages(GrProxyProvider* proxyProvider, GrAtlasGenerationCounter* generationCounter) {
    SkASSERT(SkIsPow2(fTextureWidth) && SkIsPow2(fTextureHeight));
    SkISize dims = {fTextureWidth, fTextureHeight};
    int numPlotsX = fTextureWidth / fPlotWidth;
    int numPlotsY = fTextureHeight / fPlotHeight;
    GrColorType grColorType = SkColorTypeToGrColorType(fColorType);
    for (uint32_t i = 0; i < this->maxPages(); ++i) {
        skgpu::Swizzle swizzle = proxyProvider->caps()->getReadSwizzle(fFormat, grColorType);
        if (GrColorTypeIsAlphaOnly(grColorType)) { swizzle = skgpu::Swizzle::Concat(swizzle, skgpu::Swizzle("aaaa")); }
        sk_sp<GrSurfaceProxy> proxy = proxyProvider->createProxy(
                fFormat, dims, GrRenderable::kNo, 1, skgpu::Mipmapped::kNo, SkBackingFit::kExact,
                skgpu::Budgeted::kYes, GrProtected::kNo, fLabel, GrInternalSurfaceFlags::kNone,
                GrSurfaceProxy::UseAllocator::kNo);
        if (!proxy) { return false; }
        fViews[i] = GrSurfaceProxyView(std::move(proxy), kTopLeft_GrSurfaceOrigin, swizzle);
        fPages[i].fPlotArray = std::make_unique<sk_sp<GrPlot>[]>(numPlotsX * numPlotsY);
        sk_sp<GrPlot>* currPlot = fPages[i].fPlotArray.get();
        for (int y = numPlotsY - 1, r = 0; y >= 0; --y, ++r) {
            for (int x = numPlotsX - 1, c = 0; x >= 0; --x, ++c) {
                uint32_t plotIndex = r * numPlotsX + c;
                currPlot->reset(new GrPlot(i, plotIndex, generationCounter, x, y,
                                           fPlotWidth, fPlotHeight, fColorType, fBytesPerPixel));
                fPages[i].fPlotList.addToHead(currPlot->get());
                ++currPlot;
            }
        }
    }
    return true;
}

bool GrDrawOpAtlas::activateNewPage(GrResourceProvider* resourceProvider) {
    SkASSERT(fNumActivePages < this->maxPages());
    if (!fViews[fNumActivePages].proxy()->instantiate(resourceProvider)) { return false; }
    if constexpr (kDumpAtlasData) { SkDebugf("activated page#: %u\n", fNumActivePages); }
    ++fNumActivePages;
    return true;
}

inline void GrDrawOpAtlas::deactivateLastPage() {
    SkASSERT(fNumActivePages);
    uint32_t lastPageIndex = fNumActivePages - 1;
    int numPlotsX = fTextureWidth / fPlotWidth;
    int numPlotsY = fTextureHeight / fPlotHeight;
    fPages[lastPageIndex].fPlotList.reset();
    for (int r = 0; r < numPlotsY; ++r) {
        for (int c = 0; c < numPlotsX; ++c) {
            uint32_t plotIndex = r * numPlotsX + c;
            GrPlot* currPlot = fPages[lastPageIndex].fPlotArray[plotIndex].get();
            currPlot->resetRects(/*freeData=*/false);
            currPlot->resetFlushesSinceLastUsed();
            SkDEBUGCODE(currPlot->resetListPtrs());
            fPages[lastPageIndex].fPlotList.addToHead(currPlot);
        }
    }
    fViews[lastPageIndex].proxy()->deinstantiate();
    --fNumActivePages;
}

GrDrawOpAtlasConfig::GrDrawOpAtlasConfig(int maxTextureSize, size_t maxBytes) {
    RsDrawOpAtlasConfig cfg;
    skia_rs_ganesh_atlas_config_init(maxTextureSize, maxBytes, &cfg);
    fARGBDimensions = to_sk_isize(cfg.argb_dimensions);
    fMaxTextureSize = cfg.max_texture_size;
}

SkISize GrDrawOpAtlasConfig::atlasDimensions(skgpu::MaskFormat type) const {
    RsDrawOpAtlasConfig cfg{to_rs_isize(fARGBDimensions), fMaxTextureSize};
    ISize out;
    skia_rs_ganesh_atlas_config_atlas_dims(&cfg, static_cast<int32_t>(type), &out);
    return to_sk_isize(out);
}

SkISize GrDrawOpAtlasConfig::plotDimensions(skgpu::MaskFormat type) const {
    RsDrawOpAtlasConfig cfg{to_rs_isize(fARGBDimensions), fMaxTextureSize};
    ISize out;
    skia_rs_ganesh_atlas_config_plot_dims(&cfg, static_cast<int32_t>(type), &out);
    return to_sk_isize(out);
}

// 3. GrDynamicAtlas.cpp
class GrDynamicAtlas::Node {
public: Node(Node* previous, DynamicAtlasNode* rustNode) : fPrevious(previous), fRustNode(rustNode) {}
    ~Node() { skia_rs_ganesh_atlas_dynamic_node_free(fRustNode); }
    Node* previous() const { return fPrevious; }
    bool addRect(int w, int h, SkIPoint16* loc) {
        return skia_rs_ganesh_atlas_dynamic_node_add_rect(fRustNode, w, h, &loc->fX, &loc->fY);
    }
private: const raw_ptr<Node> fPrevious;
    DynamicAtlasNode* fRustNode;
};

sk_sp<GrTextureProxy> GrDynamicAtlas::MakeLazyAtlasProxy(LazyInstantiateAtlasCallback&& callback,
        GrColorType colorType, InternalMultisample internalMultisample, const GrCaps& caps,
        GrSurfaceProxy::UseAllocator useAllocator) {
    GrBackendFormat format = caps.getDefaultBackendFormat(colorType, GrRenderable::kYes);
    int sampleCount = 1;
    if (InternalMultisample::kYes == internalMultisample) { sampleCount = caps.internalMultisampleCount(format); }
    return GrProxyProvider::MakeFullyLazyProxy(
            std::move(callback), format, GrRenderable::kYes, sampleCount, GrProtected::kNo, caps, useAllocator);
}

GrDynamicAtlas::GrDynamicAtlas(GrColorType colorType, InternalMultisample internalMultisample,
                               SkISize initialSize, int maxAtlasSize, const GrCaps& caps,
                               RectanizerAlgorithm algorithm) : fColorType(colorType)
        , fInternalMultisample(internalMultisample), fMaxAtlasSize(maxAtlasSize), fRectanizerAlgorithm(algorithm) {
    SkASSERT(fMaxAtlasSize <= caps.maxTextureSize());
    this->reset(initialSize, caps);
}

GrDynamicAtlas::~GrDynamicAtlas() {}
void GrDynamicAtlas::reset(SkISize initialSize, const GrCaps& caps) {
    fNodeAllocator.reset();
    ISize dims;
    skia_rs_ganesh_atlas_dynamic_reset_dims(initialSize.width(), initialSize.height(), fMaxAtlasSize, &dims);
    fWidth = dims.width;
    fHeight = dims.height;
    fTopNode = nullptr;
    fDrawBounds.setEmpty();
    fTextureProxy = MakeLazyAtlasProxy([this](GrResourceProvider* resourceProvider, const LazyAtlasDesc& desc) {
                if (!fBackingTexture) {
                    fBackingTexture = resourceProvider->createTexture(fTextureProxy->backingStoreDimensions(),
                            desc.fFormat, desc.fTextureType, desc.fRenderable, desc.fSampleCnt, desc.fMipmapped,
                            desc.fBudgeted, desc.fProtected, desc.fLabel);
                }
                return GrSurfaceProxy::LazyCallbackResult(fBackingTexture);
            }, fColorType, fInternalMultisample, caps, GrSurfaceProxy::UseAllocator::kNo);
    fBackingTexture = nullptr;
}

GrDynamicAtlas::Node* GrDynamicAtlas::makeNode(Node* previous, int l, int t, int r, int b) {
    int32_t algo = (fRectanizerAlgorithm == RectanizerAlgorithm::kSkyline) ? 0 : 1;
    DynamicAtlasNode* rustNode = skia_rs_ganesh_atlas_dynamic_node_new(algo, l, t, r, b);
    return fNodeAllocator.make<Node>(previous, rustNode);
}

GrSurfaceProxyView GrDynamicAtlas::readView(const GrCaps& caps) const {
    return {fTextureProxy, kTextureOrigin, caps.getReadSwizzle(fTextureProxy->backendFormat(), fColorType)};
}

GrSurfaceProxyView GrDynamicAtlas::writeView(const GrCaps& caps) const {
    return {fTextureProxy, kTextureOrigin, caps.getWriteSwizzle(fTextureProxy->backendFormat(), fColorType)};
}

bool GrDynamicAtlas::addRect(int width, int height, SkIPoint16* location) {
    SkASSERT(!this->isInstantiated());
    if (!this->internalPlaceRect(width, height, location)) { return false; }
    fDrawBounds.fWidth = std::max(fDrawBounds.width(), location->x() + width);
    fDrawBounds.fHeight = std::max(fDrawBounds.height(), location->y() + height);
    return true;
}

bool GrDynamicAtlas::internalPlaceRect(int w, int h, SkIPoint16* loc) {
    if (std::max(h, w) > fMaxAtlasSize) { return false; }
    if (std::min(h, w) <= 0) {
        loc->set(0, 0);
        return true;
    }
    if (!fTopNode) {
        if (w > fWidth) { fWidth = std::min(skia_rs_ganesh_atlas_dynamic_next_pow2(w), fMaxAtlasSize); }
        if (h > fHeight) { fHeight = std::min(skia_rs_ganesh_atlas_dynamic_next_pow2(h), fMaxAtlasSize); }
        fTopNode = this->makeNode(nullptr, 0, 0, fWidth, fHeight);
    }
    for (Node* node = fTopNode; node; node = node->previous()) {
        if (node->addRect(w, h, loc)) { return true; }
    }
    do {
        RsGrowthStep step;
        skia_rs_ganesh_atlas_dynamic_growth_step(fWidth, fHeight, fMaxAtlasSize, &step);
        if (!step.can_grow) { return false; }
        fWidth = step.new_width;
        fHeight = step.new_height;
        fTopNode = this->makeNode(fTopNode, step.node_l, step.node_t, step.node_r, step.node_b);
    } while (!fTopNode->addRect(w, h, loc));
    return true;
}

bool GrDynamicAtlas::instantiate(GrOnFlushResourceProvider* onFlushRP, sk_sp<GrTexture> backingTexture) {
    SkASSERT(!this->isInstantiated());
    SkASSERT(std::max(fHeight, fWidth) <= fMaxAtlasSize);
    SkASSERT(fMaxAtlasSize <= onFlushRP->caps()->maxRenderTargetSize());
    if (fTextureProxy->isFullyLazy()) { fTextureProxy->priv().setLazyDimensions(fDrawBounds); }
    SkASSERT(fTextureProxy->dimensions() == fDrawBounds);
    if (backingTexture) {
#ifdef SK_DEBUG
        auto backingRT = backingTexture->asRenderTarget();
        SkASSERT(backingRT);
        SkASSERT(backingRT->backendFormat() == fTextureProxy->backendFormat());
        SkASSERT(backingRT->numSamples() == fTextureProxy->asRenderTargetProxy()->numSamples());
        SkASSERT(backingRT->dimensions() == fTextureProxy->backingStoreDimensions());
#endif
        fBackingTexture = std::move(backingTexture);
    }
    return onFlushRP->instantiateProxy(fTextureProxy.get());
}

// 4. GrSWMaskHelper.cpp
namespace {
SkPaint make_sw_mask_paint(GrAA aa, uint8_t alpha) {
    RsSwMaskPaintConfig cfg;
    skia_rs_ganesh_atlas_sw_mask_paint_config(GrAA::kYes == aa, alpha, &cfg);
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);
    paint.setAntiAlias(cfg.anti_alias);
    paint.setColor(cfg.color);
    return paint;
}
}  // namespace

void GrSWMaskHelper::drawRect(const SkRect& rect, const SkMatrix& matrix, GrAA aa, uint8_t alpha) {
    SkMatrix translatedMatrix;
    skia_rs_ganesh_atlas_sw_mask_translate_matrix(
            reinterpret_cast<const Matrix*>(&matrix), fTranslate.fX, fTranslate.fY,
            reinterpret_cast<Matrix*>(&translatedMatrix));
    fDraw.fCTM = &translatedMatrix;
    fDraw.drawRect(rect, make_sw_mask_paint(aa, alpha));
}

void GrSWMaskHelper::drawRRect(const SkRRect& rrect, const SkMatrix& matrix, GrAA aa, uint8_t alpha) {
    SkMatrix translatedMatrix;
    skia_rs_ganesh_atlas_sw_mask_translate_matrix(
            reinterpret_cast<const Matrix*>(&matrix), fTranslate.fX, fTranslate.fY,
            reinterpret_cast<Matrix*>(&translatedMatrix));
    fDraw.fCTM = &translatedMatrix;
    fDraw.drawRRect(rrect, make_sw_mask_paint(aa, alpha));
}

void GrSWMaskHelper::drawShape(const GrStyledShape& shape, const SkMatrix& matrix, GrAA aa, uint8_t alpha) {
    RsSwMaskPaintConfig cfg;
    skia_rs_ganesh_atlas_sw_mask_paint_config(GrAA::kYes == aa, alpha, &cfg);
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);
    paint.setAntiAlias(cfg.anti_alias);
    paint.setColor(cfg.color);
    paint.setPathEffect(shape.style().refPathEffect());
    shape.style().strokeRec().applyToPaint(&paint);
    SkMatrix translatedMatrix;
    skia_rs_ganesh_atlas_sw_mask_translate_matrix(
            reinterpret_cast<const Matrix*>(&matrix), fTranslate.fX, fTranslate.fY,
            reinterpret_cast<Matrix*>(&translatedMatrix));
    fDraw.fCTM = &translatedMatrix;
    SkPath path = shape.asPath();
    if (cfg.use_coverage_path) {
        SkASSERT(0xFF == paint.getAlpha());
        fDraw.drawPathCoverage(path, paint);
    } else { fDraw.drawPath(path, paint, nullptr); }
}

void GrSWMaskHelper::drawShape(const GrShape& shape, const SkMatrix& matrix, GrAA aa, uint8_t alpha) {
    SkPaint paint = make_sw_mask_paint(aa, alpha);
    SkMatrix translatedMatrix;
    skia_rs_ganesh_atlas_sw_mask_translate_matrix(
            reinterpret_cast<const Matrix*>(&matrix), fTranslate.fX, fTranslate.fY,
            reinterpret_cast<Matrix*>(&translatedMatrix));
    fDraw.fCTM = &translatedMatrix;
    uint8_t action = skia_rs_ganesh_atlas_sw_mask_classify_shape(
            static_cast<uint8_t>(shape.type()), shape.inverted(), alpha);
    switch (action) {
        case 0:  // Skip
            return;
        case 1:  // DrawPaint
            fDraw.drawPaint(paint);
            return;
        case 2:  // DrawRect
            fDraw.drawRect(shape.rect(), paint);
            return;
        case 3:  // DrawRRect
            fDraw.drawRRect(shape.rrect(), paint);
            return;
        case 4: {  // DrawPathCoverage
            SkPath path = shape.asPath();
            SkASSERT(0xFF == paint.getAlpha());
            fDraw.drawPathCoverage(path, paint);
            return;
        }
        default: {  // DrawPath
            SkPath path = shape.asPath();
            fDraw.drawPath(path, paint, nullptr);
            return;
        }
    }
}

bool GrSWMaskHelper::init(const SkIRect& resultBounds) {
    RsSwMaskInitPlan plan;
    skia_rs_ganesh_atlas_sw_mask_init_plan(reinterpret_cast<const IRect*>(&resultBounds), &plan);
    fTranslate = {plan.translate_x, plan.translate_y};
    SkIRect bounds = to_sk_irect(plan.bounds);
    const SkImageInfo bmImageInfo = SkImageInfo::MakeA8(bounds.width(), bounds.height());
    if (!fPixels->tryAlloc(bmImageInfo)) { return false; }
    fPixels->erase(0);
    fDraw.fBlitterChooser = SkA8Blitter_Choose;
    fDraw.fDst = *fPixels;
    fRasterClip.setRect(bounds);
    fDraw.fRC = &fRasterClip;
    return true;
}

GrSurfaceProxyView GrSWMaskHelper::toTextureView(GrRecordingContext* rContext, SkBackingFit fit) {
    SkImageInfo ii = SkImageInfo::MakeA8(fPixels->width(), fPixels->height());
    size_t rowBytes = fPixels->rowBytes();
    std::optional<GrMippedBitmap> bitmap = GrMippedBitmap::Make(ii, fPixels->detachPixels(), rowBytes,
            [](void* addr, void* context) {
                (void)context;
                sk_free(addr);
            }, nullptr);
    if (!bitmap) {
        return {};
    }
    return std::get<0>(GrMakeUncachedBitmapProxyView(rContext, bitmap.value(), skgpu::Mipmapped::kNo, fit));
}
