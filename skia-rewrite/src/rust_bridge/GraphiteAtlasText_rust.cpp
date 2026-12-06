/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.24 (`skia-rs-graphite-device`),
// covering: AtlasProvider, DrawAtlas, PathAtlas, RasterPathAtlas, RasterPathUtils,
//           ComputePathAtlas, GlyphData, TextAtlasManager, TextStrike.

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
#include "src/rust_bridge/gen/skia_rs_graphite_device.h"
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

#ifndef SKIA_RS_U_FfiIRect_anonymous_to_rs_irect_SkIRect_737495
#define SKIA_RS_U_FfiIRect_anonymous_to_rs_irect_SkIRect_737495
inline FfiIRect to_rs_irect(SkIRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_irect_FfiIRect_0dd9aa
#define SKIA_RS_U_SkIRect_anonymous_from_rs_irect_FfiIRect_0dd9aa
inline SkIRect from_rs_irect(FfiIRect r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#endif
#ifndef SKIA_RS_U_FfiGraphiteRect_anonymous_to_rs_grect_const_skgp_e5f580
#define SKIA_RS_U_FfiGraphiteRect_anonymous_to_rs_grect_const_skgp_e5f580
inline FfiGraphiteRect to_rs_grect(const skgpu::graphite::Rect& r) {
    FfiGraphiteRect out;
    r.vals().store(out.vals);
    return out;
}
#endif

#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
constexpr bool kIgnoreFracTranslate = true;
#else
constexpr bool kIgnoreFracTranslate = false;
#endif
constexpr bool kBGRAIsNative = kN32_SkColorType == kBGRA_8888_SkColorType;

}  // namespace

using namespace skia_private;

namespace skgpu::graphite {

// ============================================================================
// AtlasProvider.cpp
// ============================================================================

AtlasProvider::AtlasProvider(Recorder* recorder)
        : fTextAtlasManager(std::make_unique<TextAtlasManager>(recorder))
        , fRasterPathAtlas(std::make_unique<RasterPathAtlas>(recorder))
        , fClipAtlasManager(recorder->priv().rendererProvider()->pathRendererStrategy() ==
                                    PathRendererStrategy::kRasterAtlas
                            ? std::make_unique<ClipAtlasManager>(recorder) : nullptr)
#if defined(SK_ENABLE_SPARSE_STRIPS)
        , fAlphaAtlasManager(std::make_unique<AlphaAtlasManager>(recorder))
#endif
{}
AtlasProvider::~AtlasProvider() = default;

std::unique_ptr<ComputePathAtlas> AtlasProvider::createComputePathAtlas(Recorder* r) const {
    return r->priv().caps()->computeSupport() ? ComputePathAtlas::CreateDefault(r) : nullptr;
}
RasterPathAtlas* AtlasProvider::getRasterPathAtlas() const { return fRasterPathAtlas.get(); }
ClipAtlasManager* AtlasProvider::getClipAtlasManager() const { return fClipAtlasManager.get(); }

sk_sp<TextureProxy> AtlasProvider::getAtlasTexture(Recorder* r, uint16_t w, uint16_t h,
                                                   SkColorType ct, uint16_t id, bool storage) {
    uint64_t key = skia_rs_graphite_device_atlas_texture_pool_key(w, h, static_cast<int32_t>(ct), id);
    if (auto it = fTexturePool.find(key); it != fTexturePool.end()) return it->second;
    const Caps* caps = r->priv().caps();
    auto ti = storage ? caps->getDefaultStorageTextureInfo(ct)
                      : caps->getDefaultSampledTextureInfo(ct, Mipmapped::kNo,
                                                           r->priv().isProtected(), Renderable::kNo);
    auto proxy = TextureProxy::Make(caps, r->priv().resourceProvider(), {w, h}, ti,
                                    Budgeted::kYes, "AtlasProviderTexture");
    if (proxy) fTexturePool[key] = proxy;
    return proxy;
}

void AtlasProvider::freeGpuResources() {
    fTextAtlasManager->freeGpuResources();
    if (fRasterPathAtlas) fRasterPathAtlas->freeGpuResources();
    if (fClipAtlasManager) fClipAtlasManager->freeGpuResources();
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (fAlphaAtlasManager) fAlphaAtlasManager->freeGpuResources();
#endif
    fTexturePool.clear();
}

void AtlasProvider::recordUploads(DrawContext* dc) {
    if (!fTextAtlasManager->recordUploads(dc)) {
        SKIA_LOG_E("TextAtlasManager uploads have failed -- may see invalid results.");
    }
    if (fRasterPathAtlas) fRasterPathAtlas->recordUploads(dc);
    if (fClipAtlasManager) fClipAtlasManager->recordUploads(dc);
#if defined(SK_ENABLE_SPARSE_STRIPS)
    if (fAlphaAtlasManager) fAlphaAtlasManager->recordUploads(dc);
#endif
}

void AtlasProvider::compact() {
    fTextAtlasManager->compact();
    if (fRasterPathAtlas) fRasterPathAtlas->compact();
    if (fClipAtlasManager) fClipAtlasManager->compact();
}

void AtlasProvider::invalidateAtlases() {
    fTextAtlasManager->evictAtlases();
    if (fRasterPathAtlas) fRasterPathAtlas->evictAtlases();
    if (fClipAtlasManager) fClipAtlasManager->evictAtlases();
}

// ============================================================================
// DrawAtlas.cpp
// ============================================================================

namespace {
inline void copy_pixels(std::byte* dst, size_t dstRB, const std::byte* src, size_t srcRB,
                        SkISize size, size_t bpp) {
    skia_rs_graphite_device_copy_atlas_pixels(
            reinterpret_cast<uint8_t*>(dst), dstRB, reinterpret_cast<const uint8_t*>(src), srcRB,
            size.width(), size.height(), bpp, kBGRAIsNative);
}
SkPixmap make_inset_pixmap(SkISize dims, MaskFormat fmt, std::byte* addr, size_t rb,
                           int padding, std::optional<SkColor> clearColor) {
    SkPixmap outer{SkImageInfo::Make(dims, MaskFormatToColorType(fmt), kOpaque_SkAlphaType), addr, rb};
    if (clearColor) outer.erase(*clearColor);
    SkPixmap inner;
    SkAssertResult(outer.extractSubset(&inner, SkIRect::MakeSize(dims).makeInset(padding, padding)));
    return inner;
}
}  // namespace

#ifdef SK_DEBUG
void DrawAtlas::validate(const AtlasLocator& al) const {
    int nx = fTextureWidth / fPlotWidth, ny = fTextureHeight / fPlotHeight;
    auto tl = al.topLeft();
    SkASSERT(al.plotIndex() == static_cast<uint32_t>(
            (ny - tl.y() / fPlotHeight - 1) * nx + (nx - tl.x() / fPlotWidth - 1)));
}
#endif

std::unique_ptr<DrawAtlas> DrawAtlas::Make(MaskFormat fmt, int w, int h, int pw, int ph,
                                           GenerationCounter* gc, AllowMultitexturing multi,
                                           UseStorageTextures storage, PlotEvictionCallback* evictor,
                                           std::string_view label) {
    std::unique_ptr<DrawAtlas> atlas(new DrawAtlas(fmt, w, h, pw, ph, gc, multi, storage, label));
    if (evictor) atlas->fEvictionCallbacks.emplace_back(evictor);
    return atlas;
}

DrawAtlas::DrawAtlas(MaskFormat fmt, int w, int h, int pw, int ph, GenerationCounter* gc,
                     AllowMultitexturing multi, UseStorageTextures storage, std::string_view label)
        : fMaskFormat(fmt), fTextureWidth(w), fTextureHeight(h), fPlotWidth(pw), fPlotHeight(ph)
        , fUseStorageTextures(storage), fLabel(label)
        , fAtlasID(skia_rs_graphite_device_next_atlas_id())
        , fGenerationCounter(gc), fAtlasGeneration(gc->next())
        , fPrevFlushToken(Token::InvalidToken()), fFlushesSinceLastUse(0)
        , fMaxPages(multi == AllowMultitexturing::kYes ? kMaxMultitexturePages : 1)
        , fNumActivePages(0) {
    fNumPlots = (w / pw) * (h / ph);
    this->createPages(gc);
}

inline void DrawAtlas::processEvictionAndResetRects(Plot* plot, bool freeData) {
    if (!plot->isEmpty()) {
        const PlotLocator& loc = plot->plotLocator();
        for (PlotEvictionCallback* ev : fEvictionCallbacks) ev->evict(loc);
        fAtlasGeneration = fGenerationCounter->next();
    }
    plot->recycle(freeData);
}

inline void DrawAtlas::updatePlot(Plot* plot, AtlasLocator* al) {
    this->makeMRU(plot, plot->pageIndex());
    al->updatePlotLocator(plot->plotLocator());
    SkDEBUGCODE(this->validate(*al);)
}

bool DrawAtlas::addRectToPage(unsigned int pageIdx, int w, int h, AtlasLocator* al) {
    PlotList::Iter iter;
    iter.init(fPages[pageIdx].fPlotList, PlotList::Iter::kHead_IterStart);
    for (Plot* p = iter.get(); p; p = iter.next()) {
        if (p->addRect(w, h, al)) { this->updatePlot(p, al); return true; }
    }
    return false;
}

bool DrawAtlas::recordUploads(DrawContext* dc, Recorder* recorder) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    const SkColorType ct = MaskFormatToColorType(fMaskFormat);
    const SkColorInfo ci(ct, kUnknown_SkAlphaType, nullptr);
    for (uint32_t pg = 0; pg < fNumActivePages; ++pg) {
        PlotList::Iter iter;
        iter.init(fPages[pg].fPlotList, PlotList::Iter::kHead_IterStart);
        TextureProxyView view{fProxies[pg], ReadSwizzleForColorType(ct, fProxies[pg]->format())};
        for (Plot* p = iter.get(); p; p = iter.next()) {
            if (!p->needsUpload()) continue;
            auto [ptr, dstRect] = p->prepareForUpload();
            if (dstRect.isEmpty()) continue;
            MipLevel lvl{ptr, p->rowBytes()};
            if (!dc->recordUpload(recorder, UploadSource::Make(
                        recorder->priv().caps(), view, ci, ci, SkSpan(&lvl, 1), dstRect))) {
                return false;
            }
        }
    }
    return true;
}

DrawAtlas::ErrorCode DrawAtlas::addRect(Recorder* r, int w, int h, AtlasLocator* al) {
    if (w > fPlotWidth || h > fPlotHeight || w < 0 || h < 0) return ErrorCode::kError;
    if (w == 0 || h == 0) {
        if (fNumActivePages == 0) this->activateNewPage(r);
        al->updateRect(SkIRect::MakeEmpty());
        al->updatePlotLocator(fPages[0].fPlotList.head()->plotLocator());
        return ErrorCode::kSucceeded;
    }
    for (unsigned int pg = 0; pg < fNumActivePages; ++pg) {
        if (this->addRectToPage(pg, w, h, al)) return ErrorCode::kSucceeded;
    }
    if (fNumActivePages == this->maxPages()) {
        for (unsigned int pg = 0; pg < fNumActivePages; ++pg) {
            Plot* p = fPages[pg].fPlotList.tail();
            if (p->lastUseToken() < r->priv().tokenTracker()->nextFlushToken()) {
                this->processEvictionAndResetRects(p, false);
                SkAssertResult(p->addRect(w, h, al));
                this->updatePlot(p, al);
                return ErrorCode::kSucceeded;
            }
        }
    } else {
        return (this->activateNewPage(r) && this->addRectToPage(fNumActivePages - 1, w, h, al))
                ? ErrorCode::kSucceeded : ErrorCode::kError;
    }
    return fNumActivePages ? ErrorCode::kTryAgain : ErrorCode::kError;
}

DrawAtlas::ErrorCode DrawAtlas::addToAtlas(Recorder* r, int w, int h, const void* img,
                                           AtlasLocator* al) {
    ErrorCode ec = this->addRect(r, w, h, al);
    if (ec == ErrorCode::kSucceeded) this->findPlot(*al)->copySubImage(*al, img);
    return ec;
}

SkPixmap DrawAtlas::prepForRender(const AtlasLocator& loc, int pad, std::optional<SkColor> initCol) {
    return this->findPlot(loc)->prepForRender(loc, pad, initCol);
}

void DrawAtlas::compact(Token startToken) {
    if (fNumActivePages < 1) { fPrevFlushToken = startToken; return; }
    std::vector<FfiCompactPlotState> states;
    states.reserve(fNumActivePages * fNumPlots);
    size_t pageCounts[kMaxMultitexturePages] = {};
    PlotList::Iter iter;
    for (uint32_t pg = 0; pg < fNumActivePages; ++pg) {
        iter.init(fPages[pg].fPlotList, PlotList::Iter::kHead_IterStart);
        for (Plot* p = iter.get(); p; p = iter.next()) {
            states.push_back({pg, p->plotLocator().plotIndex(), p->lastUseToken().value(),
                              p->flushesSinceLastUsed()});
            pageCounts[pg]++;
        }
    }
    int32_t newFlushes = fFlushesSinceLastUse;
    FfiCompactionAction buf[128];
    auto call = [&](FfiCompactionAction* out, size_t cap) {
        return skia_rs_graphite_device_plan_atlas_compaction(
                states.data(), pageCounts, fNumActivePages, fNumPlots,
                fPrevFlushToken.value(), startToken.value(), fFlushesSinceLastUse,
                &newFlushes, out, cap);
    };
    size_t n = call(buf, std::size(buf));
    std::vector<FfiCompactionAction> ov;
    const FfiCompactionAction* actions = buf;
    if (n > std::size(buf)) { ov.resize(n); call(ov.data(), ov.size()); actions = ov.data(); }

    for (size_t i = 0; i < n; ++i) {
        const auto& a = actions[i];
        switch (a.kind) {
            case 0: fPages[a.page_index].fPlotArray[a.plot_index]->resetFlushesSinceLastUsed(); break;
            case 1: fPages[a.page_index].fPlotArray[a.plot_index]->incFlushesSinceLastUsed(); break;
            case 2: this->processEvictionAndResetRects(
                            fPages[a.page_index].fPlotArray[a.plot_index].get(), a.free_data); break;
            case 3: this->deactivateLastPage(); break;
            default: break;
        }
    }
    fFlushesSinceLastUse = newFlushes;
    fPrevFlushToken = startToken;
}

bool DrawAtlas::createPages(GenerationCounter*) {
    int nx = fTextureWidth / fPlotWidth, ny = fTextureHeight / fPlotHeight;
    for (uint32_t i = 0; i < this->maxPages(); ++i) {
        fProxies[i] = nullptr;
        fPages[i].fPlotArray = std::make_unique<std::unique_ptr<Plot>[]>(nx * ny);
        auto* cur = fPages[i].fPlotArray.get();
        for (int y = ny - 1, r = 0; y >= 0; --y, ++r) {
            for (int x = nx - 1, c = 0; x >= 0; --x, ++c, ++cur) {
                *cur = Plot::Make({(int)i, x, y}, r * nx + c, {fPlotWidth, fPlotHeight}, fMaskFormat);
                fPages[i].fPlotList.addToHead(cur->get());
            }
        }
    }
    return true;
}

bool DrawAtlas::activateNewPage(Recorder* r) {
    auto ct = MaskFormatToColorType(fMaskFormat);
    const Caps* caps = r->priv().caps();
    auto ti = fUseStorageTextures == UseStorageTextures::kYes
            ? caps->getDefaultStorageTextureInfo(ct)
            : caps->getDefaultSampledTextureInfo(ct, Mipmapped::kNo, r->priv().isProtected(), Renderable::kNo);
    fProxies[fNumActivePages] = TextureProxy::Make(
            caps, r->priv().resourceProvider(), {fTextureWidth, fTextureHeight}, ti, Budgeted::kYes, fLabel);
    if (!fProxies[fNumActivePages]) return false;
    ++fNumActivePages;
    return true;
}

inline void DrawAtlas::deactivateLastPage() {
    uint32_t last = fNumActivePages - 1;
    int n = (fTextureWidth / fPlotWidth) * (fTextureHeight / fPlotHeight);
    fPages[last].fPlotList.reset();
    for (int idx = 0; idx < n; ++idx) {
        Plot* p = fPages[last].fPlotArray[idx].get();
        this->processEvictionAndResetRects(p, true);
        p->resetFlushesSinceLastUsed();
        SkDEBUGCODE(p->resetListPtrs());
        fPages[last].fPlotList.addToHead(p);
    }
    fProxies[last].reset();
    --fNumActivePages;
}

void DrawAtlas::markUsedPlotsAsFull() {
    PlotList::Iter iter;
    for (uint32_t pg = 0; pg < fNumActivePages; ++pg) {
        iter.init(fPages[pg].fPlotList, PlotList::Iter::kHead_IterStart);
        for (Plot* p = iter.get(); p; p = iter.next()) p->markFullIfUsed();
    }
}

void DrawAtlas::freeGpuResources(Token token) {
    PlotList::Iter iter;
    for (int pg = (int)fNumActivePages - 1; pg >= 0; --pg) {
        iter.init(fPages[pg].fPlotList, PlotList::Iter::kHead_IterStart);
        for (Plot* p = iter.get(); p; p = iter.next()) {
            if (skia_rs_graphite_device_token_in_interval(
                        p->lastUseToken().value(), fPrevFlushToken.value(), token.value())) {
                return;
            }
        }
        this->deactivateLastPage();
    }
}

void DrawAtlas::evictAllPlots() {
    PlotList::Iter iter;
    for (uint32_t pg = 0; pg < fNumActivePages; ++pg) {
        iter.init(fPages[pg].fPlotList, PlotList::Iter::kHead_IterStart);
        for (Plot* p = iter.get(); p; p = iter.next()) this->processEvictionAndResetRects(p, true);
    }
}

#if defined(GPU_TEST_UTILS)
int DrawAtlas::numAllocatedPlots() const { return this->iteratePlots([](const Plot* p) { return p->hasAllocation(); }); }
int DrawAtlas::numNonEmptyPlots() const { return this->iteratePlots([](const Plot* p) { return !p->isEmpty(); }); }
#endif

DrawAtlas::PlotID DrawAtlas::Plot::NextPlotID() {
    return static_cast<PlotID>(skia_rs_graphite_device_next_plot_id());
}
DrawAtlas::EntryID DrawAtlas::Plot::NextEntryID(DrawAtlas::EntryID id) {
    return static_cast<EntryID>(skia_rs_graphite_device_next_entry_id(static_cast<int32_t>(id)));
}

DrawAtlas::Plot::Plot(PlotCoord coord, uint32_t idx, SkISize dims, MaskFormat fmt)
        : fRectanizer(dims.width(), dims.height()), fLastUse(Token::InvalidToken())
        , fFlushesSinceLastUse(0), fPlotID(NextPlotID()), fPrevEntryID(EntryID::kInvalid)
        , fPlotDimensions(dims), fPlotIndex(idx), fPlotCoord(coord), fMaskFormat(fmt)
        , fDirtyRect(SkIRect::MakeEmpty()), fIsFull(false) {}
DrawAtlas::Plot::~Plot() = default;

std::optional<DrawAtlas::Plot::AddResult> DrawAtlas::Plot::addRect(SkISize size, const std::byte* img) {
    auto entry = this->makeEntry(size);
    if (!entry) return std::nullopt;
    const auto& [entryID, localPos] = *entry;
    if (img) copy_pixels(this->dataAt(localPos), this->rowBytes(), img, size.width() * this->bpp(), size, this->bpp());
    fDirtyRect.join(SkIRect::MakePtSize(localPos, size));
    return AddResult{entryID, localPos + this->topLeftInAtlas()};
}

bool DrawAtlas::Plot::addRect(int w, int h, AtlasLocator* al) {
    auto res = this->addRect({w, h}, nullptr);
    if (!res) return false;
    al->updateRect(SkIRect::MakePtSize(res->fPositionInAtlas, {w, h}));
    al->updatePlotLocator(this->plotLocator());
    al->updateRecord(Record(fPlotID, res->fEntryID));
    return true;
}

std::optional<SkIRect> DrawAtlas::Plot::entryAtlasRect(EntryID id) const {
    const Rect16* r = fEntries.find(id);
    return r ? std::optional<SkIRect>(SkIRect(*r).makeOffset(this->topLeftInAtlas())) : std::nullopt;
}

SkPixmap DrawAtlas::Plot::prepForRender(const AtlasLocator& al, int pad, std::optional<SkColor> initCol) {
    Record r = al.record();
    if (r.fPlotID != PlotID::kInvalid && r.fEntryID != EntryID::kInvalid) {
        if (SkPixmap pm = this->entryPixmap(r.fEntryID, pad, initCol); !pm.isEmpty()) return pm;
    }
    return make_inset_pixmap(al.dimensions(), fMaskFormat,
                             this->dataAt(al.topLeft() - this->topLeftInAtlas()),
                             this->rowBytes(), pad, initCol);
}

SkPixmap DrawAtlas::Plot::entryPixmap(EntryID id, int pad, std::optional<SkColor> clearCol) {
    const Rect16* r = fEntries.find(id);
    if (!r) return {};
    SkIRect lr = *r;
    return make_inset_pixmap(lr.size(), fMaskFormat, this->dataAt(lr.topLeft()),
                             this->rowBytes(), pad, clearCol);
}

void DrawAtlas::Plot::copySubImage(const AtlasLocator& al, const void* img) {
    SkIPoint localPos = al.topLeft() - this->topLeftInAtlas();
    SkISize sz = {al.width(), al.height()};
    copy_pixels(this->dataAt(localPos), this->rowBytes(),
                reinterpret_cast<const std::byte*>(img), sz.width() * this->bpp(), sz, this->bpp());
    fDirtyRect.join(SkIRect::MakePtSize(localPos, sz));
}

std::byte* DrawAtlas::Plot::dataAt(SkIPoint pt) {
    if (!fData) fData = std::make_unique<std::byte[]>(this->bpp() * fPlotDimensions.area());
    return fData.get() + skia_rs_graphite_device_plot_data_offset(
            pt.fX, pt.fY, fPlotDimensions.width(), this->bpp());
}

std::pair<const void*, SkIRect> DrawAtlas::Plot::prepareForUpload() {
    if (!fData) return {nullptr, {}};
    SkIRect aligned = from_rs_irect(skia_rs_graphite_device_aligned_dirty_rect(to_rs_irect(fDirtyRect)));
    const std::byte* ptr = fData.get() + this->rowBytes() * aligned.fTop + this->bpp() * aligned.fLeft;
    SkIRect outRect = aligned.makeOffset(this->topLeftInAtlas().fX, this->topLeftInAtlas().fY);
    fDirtyRect.setEmpty();
    fIsFull = false;
    return {ptr, outRect};
}

void DrawAtlas::Plot::recycle(bool freeData) {
    fEntries.reset();
    fRectanizer.reset();
    fPlotID = NextPlotID();
    fLastUse = Token::InvalidToken();
    fFlushesSinceLastUse = 0;
    fDirtyRect.setEmpty();
    fIsFull = false;
    if (freeData)    fData.reset();
    else if (fData)  sk_bzero(fData.get(), this->rowBytes() * fPlotDimensions.height());
}

// ============================================================================
// PathAtlas & RasterPathAtlas
// ============================================================================

PathAtlas::PathAtlas(Recorder* r, uint32_t reqW, uint32_t reqH) : fRecorder(r) {
    const Caps* caps = r->priv().caps();
    auto d = skia_rs_graphite_device_compute_path_atlas_dimensions(
            reqW, reqH, caps->maxPathAtlasTextureSize(), caps->maxTextureSize());
    fWidth = d.width; fHeight = d.height;
}
PathAtlas::~PathAtlas() = default;

std::pair<const Renderer*, std::optional<CoverageMaskShape>> PathAtlas::addShape(
        const Clip& clip, const Shape& shape, const Transform& l2d, const SkStrokeRec& style) {
    auto res = skia_rs_graphite_device_compute_path_mask_bounds(
            to_rs_grect(clip.transformedShapeBounds()), to_rs_irect(clip.scissor()));
    if (!res.valid) return {nullptr, std::nullopt};
    SkIRect bounds = from_rs_irect(res.mask_bounds);
    CoverageMaskShape::MaskInfo info;
    info.fMaskSize = {res.mask_size.width, res.mask_size.height};
    auto proxy = this->onAddShape(shape, l2d, style, bounds,
                                  {res.clipped_mask_origin.x, res.clipped_mask_origin.y},
                                  &info.fTextureOrigin);
    if (!proxy) return {nullptr, std::nullopt};
    return {fRecorder->priv().rendererProvider()->coverageMask(),
            CoverageMaskShape(shape, std::move(proxy),
                              SkM44::Translate(bounds.left(), bounds.top()), info)};
}

PathAtlas::DrawAtlasMgr::DrawAtlasMgr(size_t w, size_t h, size_t pw, size_t ph,
                                      DrawAtlas::UseStorageTextures storage,
                                      std::string_view label, const Caps* caps) {
    fDrawAtlas = DrawAtlas::Make(MaskFormat::kA8, w, h, pw, ph, this,
                                 caps->allowMultipleAtlasTextures()
                                         ? DrawAtlas::AllowMultitexturing::kYes
                                         : DrawAtlas::AllowMultitexturing::kNo,
                                 storage, this, label);
    fKeyLists.resize(fDrawAtlas->numPlots() * fDrawAtlas->maxPages());
    for (auto& kl : fKeyLists) kl.reset();
}

sk_sp<TextureProxy> PathAtlas::DrawAtlasMgr::findOrCreateEntry(
        Recorder* r, const Shape& shape, const Transform& l2d, const SkStrokeRec& strokeRec,
        SkIRect maskBounds, SkIPoint cacheMaskOrigin, SkIPoint* outPos) {
    skgpu::UniqueKey key = GeneratePathMaskKey(shape, l2d, strokeRec, cacheMaskOrigin, maskBounds.size());
    if (auto* loc = fShapeCache.find(key)) {
        *outPos = loc->topLeft() + SkIPoint{kEntryPadding, kEntryPadding};
        fDrawAtlas->setLastUseToken(*loc, r->priv().tokenTracker()->nextFlushToken());
        return SK_UNSAFE_TODO(fDrawAtlas->getProxies()[loc->pageIndex()]);
    }
    DrawAtlas::AtlasLocator loc;
    auto proxy = this->addToAtlas(r, shape, l2d, strokeRec, maskBounds, outPos, &loc);
    if (!proxy) return nullptr;
    fShapeCache.set(key, loc);
    auto* entry = new ShapeKeyEntry();
    entry->fKey = key;
    fKeyLists[fDrawAtlas->getListIndex(loc.plotLocator())].addToTail(entry);
    return proxy;
}

sk_sp<TextureProxy> PathAtlas::DrawAtlasMgr::addToAtlas(
        Recorder* r, const Shape& shape, const Transform& l2d, const SkStrokeRec& strokeRec,
        SkIRect maskBounds, SkIPoint* outPos, DrawAtlas::AtlasLocator* loc) {
    SkIRect ab = SkIRect::MakeSize(maskBounds.size()).makeOutset(kEntryPadding, kEntryPadding);
    if (fDrawAtlas->addRect(r, ab.width(), ab.height(), loc) != DrawAtlas::ErrorCode::kSucceeded) {
        return nullptr;
    }
    *outPos = loc->topLeft() + SkIPoint{kEntryPadding, kEntryPadding};
    if (!this->onAddToAtlas(shape, l2d, strokeRec, maskBounds.topLeft(), *loc)) return nullptr;
    fDrawAtlas->setLastUseToken(*loc, r->priv().tokenTracker()->nextFlushToken());
    return SK_UNSAFE_TODO(fDrawAtlas->getProxies()[loc->pageIndex()]);
}

bool PathAtlas::DrawAtlasMgr::recordUploads(DrawContext* dc, Recorder* r) {
    return fDrawAtlas->recordUploads(dc, r);
}
void PathAtlas::DrawAtlasMgr::evict(DrawAtlas::PlotLocator loc) {
    auto& list = fKeyLists[fDrawAtlas->getListIndex(loc)];
    ShapeKeyList::Iter iter;
    iter.init(list, ShapeKeyList::Iter::kHead_IterStart);
    while (ShapeKeyEntry* e = iter.get()) {
        iter.next();
        fShapeCache.remove(e->fKey);
        list.remove(e);
        delete e;
    }
}
void PathAtlas::DrawAtlasMgr::evictAll() { fDrawAtlas->evictAllPlots(); }
void PathAtlas::DrawAtlasMgr::compact(Recorder* r) {
    fDrawAtlas->compact(r->priv().tokenTracker()->nextFlushToken());
}
void PathAtlas::DrawAtlasMgr::freeGpuResources(Recorder* r) {
    fDrawAtlas->freeGpuResources(r->priv().tokenTracker()->nextFlushToken());
}

RasterPathAtlas::RasterPathAtlas(Recorder* r)
        : PathAtlas(r, 2048, 2048)
        , fCachedAtlasMgr(fWidth, fHeight, fWidth / 2, fHeight / 2, r->priv().caps())
        , fSmallPathAtlasMgr(std::max(fWidth, 512u), std::max(fHeight, 256u), 512, 256, r->priv().caps())
        , fUncachedAtlasMgr(2048, 2048, 1024, 1024, r->priv().caps()) {}

void RasterPathAtlas::recordUploads(DrawContext* dc) {
    fCachedAtlasMgr.recordUploads(dc, fRecorder);
    fSmallPathAtlasMgr.recordUploads(dc, fRecorder);
    fUncachedAtlasMgr.recordUploads(dc, fRecorder);
}

sk_sp<TextureProxy> RasterPathAtlas::onAddShape(
        const Shape& shape, const Transform& l2d, const SkStrokeRec& strokeRec,
        SkIRect maskBounds, SkIPoint cacheMaskOrigin, SkIPoint* outPos) {
    sk_sp<TextureProxy> proxy;
    if (!shape.isVolatilePath()) {
        if (skia_rs_graphite_device_is_small_raster_path(to_rs_irect(maskBounds))) {
            proxy = fSmallPathAtlasMgr.findOrCreateEntry(
                    fRecorder, shape, l2d, strokeRec, maskBounds, cacheMaskOrigin, outPos);
        }
        if (!proxy) {
            proxy = fCachedAtlasMgr.findOrCreateEntry(
                    fRecorder, shape, l2d, strokeRec, maskBounds, cacheMaskOrigin, outPos);
        }
    }
    if (!proxy) {
        DrawAtlas::AtlasLocator loc;
        proxy = fUncachedAtlasMgr.addToAtlas(fRecorder, shape, l2d, strokeRec, maskBounds, outPos, &loc);
    }
    if (proxy) return proxy;

    skgpu::UniqueKey key = GeneratePathMaskKey(shape, l2d, strokeRec, cacheMaskOrigin, maskBounds.size());
    struct Ctx { const Shape& s; const Transform& t; const SkStrokeRec& sr; SkIRect b; }
        ctx{shape, l2d, strokeRec, maskBounds};
    *outPos = {kEntryPadding, kEntryPadding};
    return fRecorder->priv().proxyCache()->findOrCreateCachedProxy(
            fRecorder, key, &ctx, [](const void* raw) {
                const auto* c = static_cast<const Ctx*>(raw);
                auto [bm, helper] = RasterMaskHelper::Allocate(c->b.size(), -c->b.topLeft(), kEntryPadding);
                helper.drawShape(c->s, c->t, c->sr);
                bm.setImmutable();
                return bm;
            });
}

bool RasterPathAtlas::RasterAtlasMgr::onAddToAtlas(
        const Shape& shape, const Transform& l2d, const SkStrokeRec& strokeRec,
        SkIVector offset, const DrawAtlas::AtlasLocator& loc) {
    RasterMaskHelper(fDrawAtlas->prepForRender(loc, kEntryPadding), -offset)
            .drawShape(shape, l2d, strokeRec);
    return true;
}

// ============================================================================
// RasterPathUtils.cpp
// ============================================================================

std::tuple<SkBitmap, RasterMaskHelper> RasterMaskHelper::Allocate(
        SkISize size, SkIVector trans, int pad, SkAlpha initAlpha) {
    SkBitmap bm;
    bm.allocPixels(SkImageInfo::MakeA8({size.width() + 2 * pad, size.height() + 2 * pad}));
    SK_UNSAFE_TODO(memset(bm.getAddr(0, 0), initAlpha, bm.computeByteSize()));
    SkPixmap inner;
    SkAssertResult(bm.pixmap().extractSubset(&inner, SkIRect::MakePtSize({pad, pad}, size)));
    return {std::move(bm), RasterMaskHelper{inner, trans}};
}

RasterMaskHelper::RasterMaskHelper(SkPixmap pm, SkIVector trans)
        : fPixels{pm}, fRasterClip{SkIRect::MakeSize(pm.dimensions())} {
    fTranslate = {static_cast<float>(trans.fX), static_cast<float>(trans.fY)};
}

static skcpu::Draw make_draw(const SkPixmap& pm, const SkRasterClip& rc, const SkMatrix& m) {
    skcpu::Draw d;
    d.fDst = pm; d.fBlitterChooser = SkA8Blitter_Choose; d.fCTM = &m; d.fRC = &rc;
    return d;
}

void RasterMaskHelper::drawShape(const Shape& shape, const Transform& l2d, const SkStrokeRec& sr) {
    SkPaint p;
    p.setBlendMode(SkBlendMode::kSrc); p.setAntiAlias(true); p.setColor(SK_ColorWHITE);
    sr.applyToPaint(&p);
    SkMatrix m = SkMatrix(l2d);
    m.postTranslate(fTranslate.fX, fTranslate.fY);
    SkPath path = shape.asPath();
    if (path.isInverseFillType()) path.toggleInverseFillType();
    make_draw(fPixels, fRasterClip, m).drawPathCoverage(path, p);
}

void RasterMaskHelper::drawClip(const Shape& shape, const Transform& l2d, uint8_t alpha) {
    SkPaint p;
    p.setBlendMode(SkBlendMode::kSrc); p.setAntiAlias(true);
    p.setColor(SkColorSetARGB(alpha, 0xFF, 0xFF, 0xFF));
    SkMatrix m = SkMatrix(l2d);
    m.postTranslate(fTranslate.fX, fTranslate.fY);
    SkPath path = shape.asPath();
    skcpu::Draw d = make_draw(fPixels, fRasterClip, m);
    if (alpha == 0xFF) d.drawPathCoverage(path, p);
    else               d.drawPath(path, p, nullptr);
}

uint32_t add_transform_key(skgpu::UniqueKey::Builder* b, int start, const Transform& xform) {
    SkMatrix m = xform.matrix().asM33();
    auto kw = skia_rs_graphite_device_encode_transform_key(
            m.get(SkMatrix::kMScaleX), m.get(SkMatrix::kMScaleY), m.get(SkMatrix::kMSkewX),
            m.get(SkMatrix::kMSkewY), m.get(SkMatrix::kMTransX), m.get(SkMatrix::kMTransY),
            kIgnoreFracTranslate);
    for (int i = 0; i < 4; ++i) (*b)[start + i] = kw.words[i];
    return kw.frac_bits;
}

skgpu::UniqueKey GeneratePathMaskKey(const Shape& shape, const Transform& xform,
                                     const SkStrokeRec& sr, SkIPoint origin, SkISize size) {
    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    SkMatrix m = xform.matrix().asM33();
    uint32_t hdr[10];
    size_t sz = skia_rs_graphite_device_build_path_mask_key_header(
            {origin.x(), origin.y()}, {size.width(), size.height()},
            m.get(SkMatrix::kMScaleX), m.get(SkMatrix::kMScaleY), m.get(SkMatrix::kMSkewX),
            m.get(SkMatrix::kMSkewY), m.get(SkMatrix::kMTransX), m.get(SkMatrix::kMTransY),
            static_cast<uint32_t>(sr.getStyle()), static_cast<uint32_t>(sr.getCap()),
            static_cast<uint32_t>(sr.getJoin()), sr.getWidth(), sr.getMiter(),
            kIgnoreFracTranslate, hdr, std::size(hdr));
    skgpu::UniqueKey key;
    skgpu::UniqueKey::Builder b(&key, kDomain, static_cast<uint16_t>(sz) + shape.keySize(), "Raster Path Mask");
    for (size_t i = 0; i < sz; ++i) b[i] = hdr[i];
    shape.writeKey(&b[sz], false);
    return key;
}

skgpu::UniqueKey GenerateClipMaskKey(uint32_t stackRecordID,
                                     const ClipStack::ElementList* elements,
                                     SkIRect maskDevBounds, bool includeBounds,
                                     SkIRect* keyBounds, bool* usesPathKey) {
    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    std::vector<FfiClipKeyElementInput> in;
    in.reserve(elements->size());
    for (int i = 0; i < elements->size(); ++i) {
        const auto* e = (*elements)[i];
        SkMatrix m = e->fLocalToDevice.matrix().asM33();
        in.push_back({static_cast<uint32_t>(e->fLocalToDevice.type()),
                      to_rs_grect(e->fLocalToDevice.mapRect(e->fShape.bounds())),
                      m.get(SkMatrix::kMScaleX), m.get(SkMatrix::kMScaleY), m.get(SkMatrix::kMSkewX),
                      m.get(SkMatrix::kMSkewY), m.get(SkMatrix::kMTransX), m.get(SkMatrix::kMTransY),
                      static_cast<uint32_t>(e->fOp), static_cast<uint16_t>(e->fShape.keySize())});
    }
    auto plan = skia_rs_graphite_device_plan_clip_mask_key(
            in.data(), in.size(), to_rs_irect(maskDevBounds), includeBounds, kIgnoreFracTranslate);
    skgpu::UniqueKey key;
    if (plan.uses_path_key) {
        skgpu::UniqueKey::Builder b(&key, kDomain, plan.total_key_size, "Clip Path Mask");
        int idx = 0;
        for (uint32_t i = 0; i < plan.num_elements; ++i) {
            for (int w = 0; w < 7; ++w) b[idx + w] = plan.element_headers[i][w];
            const Shape& s = (*elements)[i]->fShape;
            s.writeKey(&b[idx + 7], true);
            idx += 7 + s.keySize();
        }
        *keyBounds = from_rs_irect(plan.key_bounds);
        if (plan.has_packed_bounds) { b[idx] = plan.packed_bounds[0]; b[idx + 1] = plan.packed_bounds[1]; }
        *usesPathKey = true;
    } else {
        skgpu::UniqueKey::Builder b(&key, kDomain, 1, "Clip SaveRecord Mask");
        b[0] = stackRecordID;
        *usesPathKey = false;
        *keyBounds = {};
    }
    return key;
}

// ============================================================================
// ComputePathAtlas.cpp
// ============================================================================

ComputePathAtlas::ComputePathAtlas(Recorder* r)
        : PathAtlas(r, 4096, 4096), fRectanizer(this->width(), this->height()) {}

bool ComputePathAtlas::initializeTextureIfNeeded() {
    if (!fTexture) {
        fTexture = fRecorder->priv().getOrCreateAtlasProvider()->getAtlasTexture(
                fRecorder, this->width(), this->height(),
                ComputeShaderCoverageMaskTargetFormat(fRecorder->priv().caps()), 0, true);
    }
    return fTexture != nullptr;
}

bool ComputePathAtlas::isSuitableForAtlasing(const Rect& shapeBounds, const Rect& clipBounds) const {
    return skia_rs_graphite_device_is_suitable_for_compute_atlasing(
            this->width(), this->height(), to_rs_grect(shapeBounds), to_rs_grect(clipBounds));
}

sk_sp<TextureProxy> ComputePathAtlas::addRect(SkISize sz, SkIPoint16* outPos) {
    if (!this->initializeTextureIfNeeded()) { SKIA_LOG_E("Failed to instantiate an atlas texture"); return nullptr; }
    return fRectanizer.addPaddedRect(sz.width(), sz.height(), kEntryPadding, outPos) ? fTexture : nullptr;
}

void ComputePathAtlas::reset() { fRectanizer.reset(); this->onReset(); }

std::unique_ptr<ComputePathAtlas> ComputePathAtlas::CreateDefault(Recorder* r) {
#ifdef SK_ENABLE_VELLO_SHADERS
    return std::make_unique<VelloComputePathAtlas>(r);
#else
    return nullptr;
#endif
}

// ============================================================================
// text/GlyphData, TextAtlasManager, TextStrike
// ============================================================================

GlyphData::GlyphData(sk_sp<TextStrike> strike, Recorder* r, sktext::gpu::RendererData rd)
        : fTextStrike{std::move(strike)}
        , fRenderData(r->priv().getOrCreateAtlasProvider()->textAtlasManager()->resolveRendererData(rd)) {}
GlyphData::~GlyphData() = default;

Glyph GlyphData::makeGlyphFromID(SkPackedGlyphID id) {
    return Glyph{fTextStrike->getGlyph({id, fRenderData.maskFormat, fRenderData.srcPadding, fRenderData.isSDF})};
}

std::tuple<bool, int> GlyphData::regenerateAtlas(int begin, int end,
                                                 sktext::gpu::GlyphVector& gv, Recorder* r) {
    auto* mgr = r->priv().getOrCreateAtlasProvider()->textAtlasManager();
    auto* tok = r->priv().tokenTracker();
    unsigned int nProxies;
    if (!mgr->getProxies(fRenderData.maskFormat, &nProxies)) {
        SkDebugf("Could not allocate backing texture for atlas\n");
        return {false, 0};
    }
    if (fAtlasGeneration != mgr->atlasGeneration(fRenderData.maskFormat)) {
        fBulkUseUpdater.reset();
        SkBulkGlyphMetricsAndImages mni{fTextStrike->strikeSpec()};
        int placed = 0; bool ok = true;
        SkSpan<const Glyph> glyphs = gv.accessBackendGlyphs<Glyph>();
        for (int i = begin; i < end; ++i) {
            const Glyph& g = glyphs[i];
            if (!mgr->hasGlyph(g.entry())) {
                auto ec = mgr->addGlyphToAtlas(*mni.glyph(g.packedID()), &g.entry());
                if (ec != DrawAtlas::ErrorCode::kSucceeded) { ok = ec != DrawAtlas::ErrorCode::kError; break; }
            }
            mgr->addGlyphToBulkAndSetUseToken(&fBulkUseUpdater, g.entry(), tok->nextFlushToken());
            ++placed;
        }
        if (ok && begin == 0 && placed == gv.glyphCount()) {
            fAtlasGeneration = mgr->atlasGeneration(fRenderData.maskFormat);
        }
        return {ok, placed};
    }
    if (end == gv.glyphCount()) {
        mgr->setUseTokenBulk(fBulkUseUpdater, tok->nextFlushToken(), fRenderData.maskFormat);
    }
    return {true, end - begin};
}

void GlyphData::fillInstanceData(const sktext::gpu::VertexFiller& vf, SkSpan<const Glyph> glyphs,
                                 DrawWriter* dw, int offset, int count, unsigned short flags,
                                 uint32_t ssboIndex, SkScalar depth) const {
    struct AtlasPt { uint16_t u, v; };
    DrawWriter::Instances inst{*dw, {}, {}, 4};
    inst.reserve(count);
    for (auto [g, lt] : SkMakeZip(glyphs.subspan(offset, count), vf.topLefts().subspan(offset, count))) {
        auto [al, at, ar, ab] = g.entry().fAtlasLocator.getUVs();
        auto d = skia_rs_graphite_device_pack_glyph_instance(
                al, at, ar, ab, lt.x(), lt.y(), flags, ssboIndex, depth);
        inst.append(1) << AtlasPt{d.size_u, d.size_v} << AtlasPt{d.uv_u, d.uv_v}
                       << SkV2{d.left, d.top} << d.page_index << d.flags
                       << d.strike_to_source_scale << d.depth << d.ssbo_index;
    }
}

using AtlasConfig = TextAtlasManager::AtlasConfig;

AtlasConfig::AtlasConfig(int maxTexSize, size_t maxBytes) {
    auto cfg = skia_rs_graphite_device_text_atlas_config_new(maxTexSize, maxBytes);
    fARGBDimensions.set(cfg.argb_dimensions.width, cfg.argb_dimensions.height);
    fMaxTextureSize = cfg.max_texture_size;
}
SkISize AtlasConfig::atlasDimensions(MaskFormat t) const {
    auto s = skia_rs_graphite_device_text_atlas_config_atlas_dimensions(
            {{fARGBDimensions.width(), fARGBDimensions.height()}, fMaxTextureSize}, static_cast<int32_t>(t));
    return {s.width, s.height};
}
SkISize AtlasConfig::plotDimensions(MaskFormat t) const {
    auto s = skia_rs_graphite_device_text_atlas_config_plot_dimensions(
            {{fARGBDimensions.width(), fARGBDimensions.height()}, fMaxTextureSize}, static_cast<int32_t>(t));
    return {s.width, s.height};
}

TextAtlasManager::TextAtlasManager(Recorder* r)
        : fRecorder(r)
        , fSupportBilerpAtlas{r->priv().caps()->supportBilerpFromGlyphAtlas()}
        , fAtlasConfig{r->priv().caps()->maxTextureSize(),
                       r->priv().caps()->glyphCacheTextureMaximumBytes()} {
    const Caps* caps = r->priv().caps();
    fAllowMultitexturing = skia_rs_graphite_device_allow_text_multitexturing(
            caps->allowMultipleAtlasTextures(), caps->shaderCaps()->fFloatIs32Bits,
            caps->shaderCaps()->fIntegerSupport)
            ? DrawAtlas::AllowMultitexturing::kYes : DrawAtlas::AllowMultitexturing::kNo;
}
TextAtlasManager::~TextAtlasManager() = default;

void TextAtlasManager::freeGpuResources() {
    Token tok = fRecorder->priv().tokenTracker()->nextFlushToken();
    for (auto& a : fAtlases) if (a) a->freeGpuResources(tok);
}
bool TextAtlasManager::hasGlyph(const GlyphEntry& g) {
    return this->getAtlas(g.fKey.maskFormat())->hasID(g.fAtlasLocator.plotLocator());
}
MaskFormat TextAtlasManager::resolveMaskFormat(MaskFormat fmt) const {
    bool rgb565 = fRecorder->priv().caps()->getDefaultSampledTextureInfo(
            kRGB_565_SkColorType, Mipmapped::kNo, Protected::kNo, Renderable::kNo).isValid();
    return static_cast<MaskFormat>(skia_rs_graphite_device_resolve_mask_format(
            static_cast<int32_t>(fmt), rgb565));
}

DrawAtlas::ErrorCode TextAtlasManager::addGlyphToAtlas(const SkGlyph& skGlyph, GlyphEntry* glyph) {
    if (!skGlyph.image()) return DrawAtlas::ErrorCode::kError;
    const int srcPad = glyph->fKey.padding();
    const MaskFormat fmt = glyph->fKey.maskFormat();
    auto padRes = skia_rs_graphite_device_compute_glyph_atlas_padding_and_size(
            srcPad, glyph->fKey.isSDF(), skGlyph.width(), skGlyph.height());
    if (!padRes.valid) return DrawAtlas::ErrorCode::kError;

    int bpp = MaskFormatBytesPerPixel(fmt);
    int rb = padRes.padded_width * bpp;
    size_t sz = padRes.padded_height * rb;
    SkAutoSMalloc<1024> storage(sz);
    void* dst = storage.get();
    if (padRes.padding > 0) {
        sk_bzero(dst, sz);
        dst = static_cast<char*>(dst) + rb + bpp;
    }
    SkAssertResult(skia_rs_graphite_device_pack_glyph_image(
            static_cast<const uint8_t*>(skGlyph.image()), skGlyph.width(), skGlyph.height(),
            skGlyph.rowBytes(), static_cast<uint8_t>(skGlyph.maskFormat()),
            static_cast<int32_t>(fmt), static_cast<uint8_t*>(dst), rb, kBGRAIsNative));
    auto ec = this->getAtlas(fmt)->addToAtlas(
            fRecorder, padRes.padded_width, padRes.padded_height, storage.get(), &glyph->fAtlasLocator);
    if (ec == DrawAtlas::ErrorCode::kSucceeded) glyph->fAtlasLocator.insetSrc(srcPad);
    return ec;
}

bool TextAtlasManager::recordUploads(DrawContext* dc) {
    for (auto& a : fAtlases) if (a && !a->recordUploads(dc, fRecorder)) return false;
    return true;
}
void TextAtlasManager::addGlyphToBulkAndSetUseToken(
        DrawAtlas::BulkUsePlotUpdater* u, const GlyphEntry& g, Token tok) {
    if (u->add(g.fAtlasLocator)) this->getAtlas(g.fKey.maskFormat())->setLastUseToken(g.fAtlasLocator, tok);
}
void TextAtlasManager::setAtlasDimensionsToMinimum_ForTesting() {
    for (auto& a : fAtlases) a = nullptr;
    new (&fAtlasConfig) AtlasConfig{2048, 0};
}
bool TextAtlasManager::initAtlas(MaskFormat fmt) {
    int idx = MaskFormatToAtlasIndex(fmt);
    if (!fAtlases[idx]) {
        SkISize ad = fAtlasConfig.atlasDimensions(fmt), pd = fAtlasConfig.plotDimensions(fmt);
        fAtlases[idx] = DrawAtlas::Make(fmt, ad.width(), ad.height(), pd.width(), pd.height(),
                                        this, fAllowMultitexturing, DrawAtlas::UseStorageTextures::kNo,
                                        nullptr, "TextAtlas");
    }
    return fAtlases[idx] != nullptr;
}
void TextAtlasManager::compact() {
    Token tok = fRecorder->priv().tokenTracker()->nextFlushToken();
    for (auto& a : fAtlases) if (a) a->compact(tok);
}

TextStrike::TextStrike(sktext::gpu::StrikeCache* sc, const SkStrikeSpec& spec)
        : TextStrikeBase(sc, spec) {}
sk_sp<TextStrike> TextStrike::GetOrCreate(sktext::gpu::StrikeCache* sc, const SkStrikeSpec& spec) {
    if (auto existing = Find(sc, spec.descriptor())) {
        return sk_ref_sp(static_cast<TextStrike*>(existing.get()));
    }
    auto s = sk_make_sp<TextStrike>(sc, spec);
    Add(sc, s);
    return s;
}
GlyphEntry* TextStrike::getGlyph(PackedGPUGlyphID id) {
    GlyphEntry* g = fCache.findOrNull(id);
    if (!g) { g = fAlloc.make<GlyphEntry>(id); fCache.set(g); this->addMemoryUsed(sizeof(GlyphEntry)); }
    return g;
}
const sktext::gpu::PackedGPUGlyphID& TextStrike::HashTraits::GetKey(const GlyphEntry* g) { return g->fKey; }
uint32_t TextStrike::HashTraits::Hash(PackedGPUGlyphID key) { return key.hash(); }

}  // namespace skgpu::graphite
