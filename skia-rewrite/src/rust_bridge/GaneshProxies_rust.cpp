/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.6 C++/Rust FFI bridge (Proxies, Views, YUVA, ProxyProvider):
// Replaces 8 C++ files under `src/gpu/ganesh/`:
//   GrProxyProvider.cpp
//   GrRenderTargetProxy.cpp
//   GrSurfaceProxy.cpp
//   GrSurfaceProxyView.cpp
//   GrTextureProxy.cpp
//   GrTextureProxyCacheAccess.cpp
//   GrTextureRenderTargetProxy.cpp
//   GrYUVATextureProxies.cpp

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextThreadSafeProxy.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrImageContext.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkYUVAInfoLocation.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrContextThreadSafeProxyPriv.h"
#include "src/gpu/ganesh/GrDeferredProxyUploader.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrGpuResource.h"
#include "src/gpu/ganesh/GrGpuResourcePriv.h"
#include "src/gpu/ganesh/GrImageContextPriv.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrRenderTask.h"
#include "src/gpu/ganesh/GrResourceCache.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrTextureProxyCacheAccess.h"
#include "src/gpu/ganesh/GrTextureProxyPriv.h"
#include "src/gpu/ganesh/GrTextureRenderTargetProxy.h"
#include "src/gpu/ganesh/GrYUVATextureProxies.h"
#include "src/gpu/ganesh/SurfaceContext.h"
#include "src/gpu/ganesh/SurfaceFillContext.h"
#include "src/gpu/ganesh/image/GrMippedBitmap.h"

#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <tuple>
#include <utility>

class GrOpFlushState;

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<int>(SkBackingFit::kApprox) == 0);
static_assert(static_cast<int>(SkBackingFit::kExact) == 1);
static_assert(static_cast<int>(SkColorChannel::kR) == 0);
static_assert(static_cast<int>(SkColorChannel::kG) == 1);
static_assert(static_cast<int>(SkColorChannel::kB) == 2);
static_assert(static_cast<int>(SkColorChannel::kA) == 3);
static_assert(SkYUVAInfo::kMaxPlanes == 4);
static_assert(SkYUVAInfo::kYUVAChannelCount == 4);

namespace {

extern "C" {

void skia_rs_ganesh_proxy_backing_store_dims(int32_t width,
                                             int32_t height,
                                             int32_t fit,
                                             bool has_target,
                                             int32_t target_w,
                                             int32_t target_h,
                                             int32_t* out_w,
                                             int32_t* out_h);
bool skia_rs_ganesh_proxy_is_functionally_exact(int32_t width, int32_t height, int32_t fit);
bool skia_rs_ganesh_proxy_can_skip_allocator(bool use_allocator,
                                             bool is_instantiated,
                                             bool target_has_scratch_key);
bool skia_rs_ganesh_proxy_copy_geometry(int32_t src_w,
                                        int32_t src_h,
                                        int32_t rect_l,
                                        int32_t rect_t,
                                        int32_t rect_r,
                                        int32_t rect_b,
                                        bool rects_must_match,
                                        int32_t* out_dst_w,
                                        int32_t* out_dst_h,
                                        int32_t* out_dst_x,
                                        int32_t* out_dst_y,
                                        int32_t* out_clip_l,
                                        int32_t* out_clip_t,
                                        int32_t* out_clip_r,
                                        int32_t* out_clip_b);
size_t skia_rs_ganesh_proxy_dump(uint32_t proxy_id,
                                 bool has_surface,
                                 uint32_t surface_id,
                                 uint8_t* out_buf,
                                 size_t out_cap);
void skia_rs_ganesh_proxy_callback_desc_dims(bool is_fully_lazy,
                                             bool is_functionally_exact,
                                             int32_t width,
                                             int32_t height,
                                             int32_t* out_w,
                                             int32_t* out_h,
                                             int32_t* out_fit);
int32_t skia_rs_ganesh_rt_proxy_max_window_rects(bool gl_rt_fboid_is_0, int32_t caps_max);
bool skia_rs_ganesh_rt_proxy_can_use_stencil(bool avoid_stencil,
                                             bool wraps_vk_scb,
                                             bool is_instantiated,
                                             bool is_lazy,
                                             bool is_opengl,
                                             bool is_texture_proxy,
                                             bool target_can_stencil);
int32_t skia_rs_ganesh_rt_proxy_uninstantiated_samples(int32_t num_samples);
bool skia_rs_ganesh_trt_proxy_needs_manual_resolve(int32_t num_samples,
                                                   bool msaa_resolves_automatically);
bool skia_rs_ganesh_proxy_views_equal(uint32_t id1,
                                      int32_t origin1,
                                      uint16_t swizzle1,
                                      uint32_t id2,
                                      int32_t origin2,
                                      uint16_t swizzle2);
uint16_t skia_rs_ganesh_proxy_view_concat_swizzle(uint16_t a, uint16_t b);
bool skia_rs_ganesh_yuva_validate_proxies(size_t num_planes,
                                          const bool* present,
                                          const bool* mipmapped,
                                          bool* out_all_mipmapped);
bool skia_rs_ganesh_yuva_validate_views(size_t num_planes,
                                        const bool* present,
                                        const int32_t* origins,
                                        const bool* mipmapped,
                                        bool* out_all_mipmapped);
bool skia_rs_ganesh_yuva_remap_swizzles(int32_t* planes,
                                        int32_t* channels,
                                        const uint16_t* plane_swizzle_keys);
void skia_rs_ganesh_proxy_provider_resolve_mipmap(int32_t width,
                                                  int32_t height,
                                                  bool requested_mipmapped,
                                                  bool* out_mipmapped,
                                                  uint8_t* out_status);
bool skia_rs_ganesh_proxy_provider_should_mip_bitmap(int32_t width,
                                                     int32_t height,
                                                     bool requested_mipmapped);
bool skia_rs_ganesh_proxy_provider_validate_promise(bool abandoned,
                                                    int32_t width,
                                                    int32_t height,
                                                    int32_t max_texture_size,
                                                    bool is_texturable,
                                                    bool mipmapped,
                                                    uint8_t* out_status);
bool skia_rs_ganesh_proxy_provider_validate_lazy(bool abandoned,
                                                 bool format_valid,
                                                 bool backend_matches,
                                                 int32_t width,
                                                 int32_t height,
                                                 int32_t max_texture_size);
bool skia_rs_ganesh_proxy_provider_validate_lazy_rt(bool abandoned,
                                                    int32_t width,
                                                    int32_t height,
                                                    int32_t max_render_target_size);

}  // extern "C"

static skgpu::Swizzle swizzle_from_key(uint16_t key) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto ch = [](uint16_t idx) -> char { return idx < 6 ? kChars[idx] : 'r'; };
    return skgpu::Swizzle(ch((key >> 0) & 0xf),
                          ch((key >> 4) & 0xf),
                          ch((key >> 8) & 0xf),
                          ch((key >> 12) & 0xf));
}

}  // namespace

// ============================================================================
// 1. GrSurfaceProxy (`src/gpu/ganesh/GrSurfaceProxy.cpp`)
// ============================================================================

#ifdef SK_DEBUG
static bool is_valid_lazy(const SkISize& dimensions, SkBackingFit fit) {
    return ((dimensions.fWidth < 0 && dimensions.fHeight < 0 && SkBackingFit::kApprox == fit) ||
            (dimensions.fWidth > 0 && dimensions.fHeight > 0));
}

static bool is_valid_non_lazy(SkISize dimensions) {
    return dimensions.fWidth > 0 && dimensions.fHeight > 0;
}
#endif

GrSurfaceProxy::LazyCallbackResult::LazyCallbackResult(sk_sp<GrSurface> surf,
                                                       bool releaseCallback,
                                                       LazyInstantiationKeyMode mode)
        : fSurface(std::move(surf)), fKeyMode(mode), fReleaseCallback(releaseCallback) {}

GrSurfaceProxy::LazyCallbackResult::LazyCallbackResult(sk_sp<GrTexture> tex)
        : LazyCallbackResult(sk_sp<GrSurface>(std::move(tex))) {}

GrSurfaceProxy::GrSurfaceProxy(const GrBackendFormat& format,
                               SkISize dimensions,
                               SkBackingFit fit,
                               skgpu::Budgeted budgeted,
                               GrProtected isProtected,
                               GrInternalSurfaceFlags surfaceFlags,
                               UseAllocator useAllocator,
                               std::string_view label)
        : fSurfaceFlags(surfaceFlags)
        , fFormat(format)
        , fDimensions(dimensions)
        , fFit(fit)
        , fBudgeted(budgeted)
        , fUseAllocator(useAllocator)
        , fIsProtected(isProtected)
        , fLabel(label) {
    SkASSERT(fFormat.isValid());
    SkASSERT(is_valid_non_lazy(dimensions));
}

GrSurfaceProxy::GrSurfaceProxy(LazyInstantiateCallback&& callback,
                               const GrBackendFormat& format,
                               SkISize dimensions,
                               SkBackingFit fit,
                               skgpu::Budgeted budgeted,
                               GrProtected isProtected,
                               GrInternalSurfaceFlags surfaceFlags,
                               UseAllocator useAllocator,
                               std::string_view label)
        : fSurfaceFlags(surfaceFlags)
        , fFormat(format)
        , fDimensions(dimensions)
        , fFit(fit)
        , fBudgeted(budgeted)
        , fUseAllocator(useAllocator)
        , fLazyInstantiateCallback(std::move(callback))
        , fIsProtected(isProtected)
        , fLabel(label) {
    SkASSERT(fFormat.isValid());
    SkASSERT(fLazyInstantiateCallback);
    SkASSERT(is_valid_lazy(dimensions, fit));
}

GrSurfaceProxy::GrSurfaceProxy(sk_sp<GrSurface> surface,
                               SkBackingFit fit,
                               UseAllocator useAllocator)
        : fTarget(std::move(surface))
        , fSurfaceFlags(fTarget->flags())
        , fFormat(fTarget->backendFormat())
        , fDimensions(fTarget->dimensions())
        , fFit(fit)
        , fBudgeted(fTarget->resourcePriv().budgetedType() == GrBudgetedType::kBudgeted
                            ? skgpu::Budgeted::kYes
                            : skgpu::Budgeted::kNo)
        , fUseAllocator(useAllocator)
        , fUniqueID(fTarget->uniqueID())
        , fIsProtected(fTarget->isProtected() ? GrProtected::kYes : GrProtected::kNo)
        , fLabel(fTarget->getLabel()) {
    SkASSERT(fFormat.isValid());
}

GrSurfaceProxy::~GrSurfaceProxy() {}

sk_sp<GrSurface> GrSurfaceProxy::createSurfaceImpl(GrResourceProvider* resourceProvider,
                                                   int sampleCnt,
                                                   GrRenderable renderable,
                                                   skgpu::Mipmapped mipmapped) const {
    SkASSERT(mipmapped == skgpu::Mipmapped::kNo || fFit == SkBackingFit::kExact);
    SkASSERT(!this->isLazy());
    SkASSERT(!fTarget);

    sk_sp<GrSurface> surface;
    if (SkBackingFit::kApprox == fFit) {
        surface = resourceProvider->createApproxTexture(fDimensions,
                                                        fFormat,
                                                        fFormat.textureType(),
                                                        renderable,
                                                        sampleCnt,
                                                        fIsProtected,
                                                        fLabel);
    } else {
        surface = resourceProvider->createTexture(fDimensions,
                                                  fFormat,
                                                  fFormat.textureType(),
                                                  renderable,
                                                  sampleCnt,
                                                  mipmapped,
                                                  fBudgeted,
                                                  fIsProtected,
                                                  fLabel);
    }
    return surface;
}

bool GrSurfaceProxy::canSkipResourceAllocator() const {
    auto peek = this->peekSurface();
    return skia_rs_ganesh_proxy_can_skip_allocator(
            fUseAllocator == UseAllocator::kYes,
            peek != nullptr,
            peek != nullptr && peek->resourcePriv().getScratchKey().isValid());
}

void GrSurfaceProxy::assign(sk_sp<GrSurface> surface) {
    SkASSERT(!fTarget && surface);
    SkDEBUGCODE(this->validateSurface(surface.get());)
    fTarget = std::move(surface);
#ifdef SK_DEBUG
    if (this->asRenderTargetProxy()) {
        SkASSERT(fTarget->asRenderTarget());
    }
    if (!this->isDDLTarget() && kInvalidGpuMemorySize != this->getRawGpuMemorySize_debugOnly()) {
        SkASSERT(fTarget->gpuMemorySize() <= this->getRawGpuMemorySize_debugOnly());
    }
#endif
}

bool GrSurfaceProxy::instantiateImpl(GrResourceProvider* resourceProvider,
                                     int sampleCnt,
                                     GrRenderable renderable,
                                     skgpu::Mipmapped mipmapped,
                                     const skgpu::UniqueKey* uniqueKey) {
    SkASSERT(!this->isLazy());
    if (fTarget) {
        if (uniqueKey && uniqueKey->isValid()) {
            SkASSERT(fTarget->getUniqueKey().isValid() && fTarget->getUniqueKey() == *uniqueKey);
        }
        return true;
    }
    sk_sp<GrSurface> surface =
            this->createSurfaceImpl(resourceProvider, sampleCnt, renderable, mipmapped);
    if (!surface) {
        return false;
    }
    if (uniqueKey && uniqueKey->isValid()) {
        resourceProvider->assignUniqueKeyToResource(*uniqueKey, surface.get());
    }
    this->assign(std::move(surface));
    return true;
}

void GrSurfaceProxy::deinstantiate() {
    SkASSERT(this->isInstantiated());
    fTarget = nullptr;
}

void GrSurfaceProxy::computeScratchKey(const GrCaps& caps, skgpu::ScratchKey* key) const {
    SkASSERT(!this->isFullyLazy());
    GrRenderable renderable = GrRenderable::kNo;
    int sampleCount = 1;
    if (const auto* rtp = this->asRenderTargetProxy()) {
        renderable = GrRenderable::kYes;
        sampleCount = rtp->numSamples();
    }
    const GrTextureProxy* tp = this->asTextureProxy();
    skgpu::Mipmapped mipmapped = tp ? tp->mipmapped() : skgpu::Mipmapped::kNo;
    GrTexture::ComputeScratchKey(caps,
                                 this->backendFormat(),
                                 this->backingStoreDimensions(),
                                 renderable,
                                 sampleCount,
                                 mipmapped,
                                 fIsProtected,
                                 key);
}

SkISize GrSurfaceProxy::backingStoreDimensions() const {
    SkASSERT(!this->isFullyLazy());
    int32_t w = 0, h = 0;
    skia_rs_ganesh_proxy_backing_store_dims(fDimensions.width(),
                                            fDimensions.height(),
                                            static_cast<int32_t>(fFit),
                                            fTarget != nullptr,
                                            fTarget ? fTarget->width() : 0,
                                            fTarget ? fTarget->height() : 0,
                                            &w,
                                            &h);
    return {w, h};
}

bool GrSurfaceProxy::isFunctionallyExact() const {
    SkASSERT(!this->isFullyLazy());
    return skia_rs_ganesh_proxy_is_functionally_exact(
            fDimensions.width(), fDimensions.height(), static_cast<int32_t>(fFit));
}

bool GrSurfaceProxy::isFormatCompressed(const GrCaps* caps) const {
    return caps->isFormatCompressed(this->backendFormat());
}

#ifdef SK_DEBUG
void GrSurfaceProxy::validate(GrContext_Base* context) const {
    if (fTarget) {
        SkASSERT(fTarget->getContext()->priv().matches(context));
    }
}
#endif

sk_sp<GrSurfaceProxy> GrSurfaceProxy::Copy(GrRecordingContext* rContext,
                                           sk_sp<GrSurfaceProxy> src,
                                           GrSurfaceOrigin origin,
                                           skgpu::Mipmapped mipmapped,
                                           SkIRect srcRect,
                                           SkBackingFit fit,
                                           skgpu::Budgeted budgeted,
                                           std::string_view label,
                                           RectsMustMatch rectsMustMatch,
                                           sk_sp<GrRenderTask>* outTask) {
    SkASSERT(!src->isFullyLazy());
    int32_t width = 0, height = 0, dstX = 0, dstY = 0;
    int32_t clipL = 0, clipT = 0, clipR = 0, clipB = 0;
    if (!skia_rs_ganesh_proxy_copy_geometry(src->width(),
                                            src->height(),
                                            srcRect.fLeft,
                                            srcRect.fTop,
                                            srcRect.fRight,
                                            srcRect.fBottom,
                                            rectsMustMatch == RectsMustMatch::kYes,
                                            &width,
                                            &height,
                                            &dstX,
                                            &dstY,
                                            &clipL,
                                            &clipT,
                                            &clipR,
                                            &clipB)) {
        return {};
    }
    srcRect = SkIRect::MakeLTRB(clipL, clipT, clipR, clipB);
    SkIPoint dstPoint = {dstX, dstY};

    auto format = src->backendFormat().makeTexture2D();
    SkASSERT(format.isValid());

    if (src->backendFormat().textureType() != GrTextureType::kExternal) {
        GrImageInfo info(GrColorType::kUnknown, kUnknown_SkAlphaType, nullptr, {width, height});
        auto dstContext = rContext->priv().makeSC(info,
                                                  format,
                                                  label,
                                                  fit,
                                                  origin,
                                                  GrRenderable::kNo,
                                                  1,
                                                  mipmapped,
                                                  src->isProtected(),
                                                  budgeted);
        sk_sp<GrRenderTask> copyTask;
        if (dstContext && (copyTask = dstContext->copy(src, srcRect, dstPoint))) {
            if (outTask) {
                *outTask = std::move(copyTask);
            }
            return dstContext->asSurfaceProxyRef();
        }
    }
    if (src->asTextureProxy()) {
        auto dstContext = rContext->priv().makeSFC(kUnknown_SkAlphaType,
                                                   nullptr,
                                                   {width, height},
                                                   fit,
                                                   format,
                                                   1,
                                                   mipmapped,
                                                   src->isProtected(),
                                                   skgpu::Swizzle::RGBA(),
                                                   skgpu::Swizzle::RGBA(),
                                                   origin,
                                                   budgeted,
                                                   label);
        GrSurfaceProxyView view(std::move(src), origin, skgpu::Swizzle::RGBA());
        if (dstContext && dstContext->blitTexture(std::move(view), srcRect, dstPoint)) {
            if (outTask) {
                *outTask = dstContext->refRenderTask();
            }
            return dstContext->asSurfaceProxyRef();
        }
    }
    return nullptr;
}

sk_sp<GrSurfaceProxy> GrSurfaceProxy::Copy(GrRecordingContext* context,
                                           sk_sp<GrSurfaceProxy> src,
                                           GrSurfaceOrigin origin,
                                           skgpu::Mipmapped mipmapped,
                                           SkBackingFit fit,
                                           skgpu::Budgeted budgeted,
                                           std::string_view label,
                                           sk_sp<GrRenderTask>* outTask) {
    SkASSERT(!src->isFullyLazy());
    auto rect = SkIRect::MakeSize(src->dimensions());
    return Copy(context,
                std::move(src),
                origin,
                mipmapped,
                rect,
                fit,
                budgeted,
                label,
                RectsMustMatch::kNo,
                outTask);
}

#if defined(GPU_TEST_UTILS)
int32_t GrSurfaceProxy::testingOnly_getBackingRefCnt() const {
    return fTarget ? fTarget->testingOnly_getRefCnt() : -1;
}

GrInternalSurfaceFlags GrSurfaceProxy::testingOnly_getFlags() const { return fSurfaceFlags; }

SkString GrSurfaceProxy::dump() const {
    bool hasSurf = (this->peekSurface() != nullptr);
    uint32_t surfId = hasSurf ? this->peekSurface()->uniqueID().asUInt() : 0;
    size_t len = skia_rs_ganesh_proxy_dump(this->uniqueID().asUInt(), hasSurf, surfId, nullptr, 0);
    SkString tmp(len);
    skia_rs_ganesh_proxy_dump(this->uniqueID().asUInt(),
                              hasSurf,
                              surfId,
                              reinterpret_cast<uint8_t*>(tmp.data()),
                              len);
    return tmp;
}
#endif

void GrSurfaceProxyPriv::exactify() {
    SkASSERT(!fProxy->isFullyLazy());
    if (this->isExact()) {
        return;
    }
    SkASSERT(SkBackingFit::kApprox == fProxy->fFit);
    fProxy->fDimensions =
            fProxy->fTarget ? fProxy->fTarget->dimensions() : fProxy->backingStoreDimensions();
    fProxy->fFit = SkBackingFit::kExact;
}

bool GrSurfaceProxyPriv::doLazyInstantiation(GrResourceProvider* resourceProvider) {
    SkASSERT(fProxy->isLazy());
    sk_sp<GrSurface> surface;
    if (const auto& uniqueKey = fProxy->getUniqueKey(); uniqueKey.isValid()) {
        surface = resourceProvider->findByUniqueKey<GrSurface>(uniqueKey);
    }
    bool syncKey = true;
    bool releaseCallback = false;
    if (!surface) {
        auto result = fProxy->fLazyInstantiateCallback(resourceProvider, fProxy->callbackDesc());
        surface = std::move(result.fSurface);
        syncKey = result.fKeyMode == GrSurfaceProxy::LazyInstantiationKeyMode::kSynced;
        releaseCallback = surface && result.fReleaseCallback;
    }
    if (!surface) {
        fProxy->fDimensions.setEmpty();
        return false;
    }
    if (fProxy->isFullyLazy()) {
        fProxy->fDimensions = surface->dimensions();
    }
    SkASSERT(fProxy->width() <= surface->width());
    SkASSERT(fProxy->height() <= surface->height());

    if (GrTextureProxy* texProxy = fProxy->asTextureProxy()) {
        texProxy->setTargetKeySync(syncKey);
        if (syncKey) {
            const skgpu::UniqueKey& key = texProxy->getUniqueKey();
            if (key.isValid()) {
                if (!surface->asTexture()->getUniqueKey().isValid()) {
                    resourceProvider->assignUniqueKeyToResource(key, surface.get());
                } else {
                    SkASSERT(surface->asTexture()->getUniqueKey() == key);
                }
            } else {
                SkASSERT(!surface->getUniqueKey().isValid());
            }
        }
    }
    this->assign(std::move(surface));
    if (releaseCallback) {
        fProxy->fLazyInstantiateCallback = nullptr;
    }
    return true;
}

#ifdef SK_DEBUG
void GrSurfaceProxy::validateSurface(const GrSurface* surface) {
    SkASSERTF(surface->backendFormat() == fFormat,
              "%s != %s",
              surface->backendFormat().toStr().c_str(),
              fFormat.toStr().c_str());
    this->onValidateSurface(surface);
}
#endif

// ============================================================================
// 2. GrTextureProxy & GrTextureProxyCacheAccess
// ============================================================================

GrTextureProxy::GrTextureProxy(const GrBackendFormat& format,
                               SkISize dimensions,
                               skgpu::Mipmapped mipmapped,
                               GrMipmapStatus mipmapStatus,
                               SkBackingFit fit,
                               skgpu::Budgeted budgeted,
                               GrProtected isProtected,
                               GrInternalSurfaceFlags surfaceFlags,
                               UseAllocator useAllocator,
                               GrDDLProvider creatingProvider,
                               std::string_view label)
        : INHERITED(
                  format, dimensions, fit, budgeted, isProtected, surfaceFlags, useAllocator, label)
        , fMipmapped(mipmapped)
        , fMipmapStatus(mipmapStatus) SkDEBUGCODE(, fInitialMipmapStatus(fMipmapStatus))
        , fCreatingProvider(creatingProvider)
        , fDeferredUploader(nullptr) {
    SkASSERT(!(fSurfaceFlags & GrInternalSurfaceFlags::kFramebufferOnly));
    if (this->textureType() == GrTextureType::kExternal) {
        fSurfaceFlags |= GrInternalSurfaceFlags::kReadOnly;
    }
}

GrTextureProxy::GrTextureProxy(LazyInstantiateCallback&& callback,
                               const GrBackendFormat& format,
                               SkISize dimensions,
                               skgpu::Mipmapped mipmapped,
                               GrMipmapStatus mipmapStatus,
                               SkBackingFit fit,
                               skgpu::Budgeted budgeted,
                               GrProtected isProtected,
                               GrInternalSurfaceFlags surfaceFlags,
                               UseAllocator useAllocator,
                               GrDDLProvider creatingProvider,
                               std::string_view label)
        : INHERITED(std::move(callback),
                    format,
                    dimensions,
                    fit,
                    budgeted,
                    isProtected,
                    surfaceFlags,
                    useAllocator,
                    label)
        , fMipmapped(mipmapped)
        , fMipmapStatus(mipmapStatus) SkDEBUGCODE(, fInitialMipmapStatus(fMipmapStatus))
        , fCreatingProvider(creatingProvider)
        , fDeferredUploader(nullptr) {
    SkASSERT(!(fSurfaceFlags & GrInternalSurfaceFlags::kFramebufferOnly));
    if (this->textureType() == GrTextureType::kExternal) {
        fSurfaceFlags |= GrInternalSurfaceFlags::kReadOnly;
    }
}

GrTextureProxy::GrTextureProxy(sk_sp<GrSurface> surf,
                               UseAllocator useAllocator,
                               GrDDLProvider creatingProvider)
        : GrSurfaceProxy(std::move(surf), SkBackingFit::kExact, useAllocator)
        , fMipmapped(fTarget->asTexture()->mipmapped())
        , fMipmapStatus(fTarget->asTexture()->mipmapStatus())
        SkDEBUGCODE(, fInitialMipmapStatus(fMipmapStatus))
        , fCreatingProvider(creatingProvider)
        , fDeferredUploader(nullptr) {
    if (fTarget->getUniqueKey().isValid()) {
        auto proxyProvider = fTarget->asTexture()->getContext()->priv().proxyProvider();
        fUniquelyKeyedProxyRegistry = proxyProvider->uniquelyKeyedProxyRegistry();
        proxyProvider->adoptUniqueKeyFromSurface(this, fTarget.get());
    }
    if (this->textureType() == GrTextureType::kExternal) {
        fSurfaceFlags |= GrInternalSurfaceFlags::kReadOnly;
    }
}

GrTextureProxy::~GrTextureProxy() {
    fTarget = nullptr;
    if (fUniqueKey.isValid() && fUniquelyKeyedProxyRegistry) {
        fUniquelyKeyedProxyRegistry->deregisterUniqueKey(fUniqueKey);
        this->clearUniqueKey();
    } else {
        SkASSERT(!fUniquelyKeyedProxyRegistry);
    }
}

bool GrTextureProxy::instantiate(GrResourceProvider* resourceProvider) {
    if (this->isLazy()) {
        return false;
    }
    if (!this->instantiateImpl(resourceProvider,
                               1,
                               GrRenderable::kNo,
                               fMipmapped,
                               fUniqueKey.isValid() ? &fUniqueKey : nullptr)) {
        return false;
    }
    SkASSERT(!this->peekRenderTarget());
    SkASSERT(this->peekTexture());
    return true;
}

sk_sp<GrSurface> GrTextureProxy::createSurface(GrResourceProvider* resourceProvider) const {
    sk_sp<GrSurface> surface =
            this->createSurfaceImpl(resourceProvider, 1, GrRenderable::kNo, fMipmapped);
    if (!surface) {
        return nullptr;
    }
    SkASSERT(!surface->asRenderTarget());
    SkASSERT(surface->asTexture());
    return surface;
}

void GrTextureProxyPriv::setDeferredUploader(std::unique_ptr<GrDeferredProxyUploader> uploader) {
    SkASSERT(!fTextureProxy->fDeferredUploader);
    fTextureProxy->fDeferredUploader = std::move(uploader);
}

void GrTextureProxyPriv::scheduleUpload(GrOpFlushState* flushState) {
    if (fTextureProxy->fDeferredUploader && fTextureProxy->isInstantiated()) {
        fTextureProxy->fDeferredUploader->scheduleUpload(flushState, fTextureProxy);
    }
}

void GrTextureProxyPriv::resetDeferredUploader() {
    SkASSERT(fTextureProxy->fDeferredUploader);
    fTextureProxy->fDeferredUploader.reset();
}

skgpu::Mipmapped GrTextureProxy::mipmapped() const {
    return this->isInstantiated() ? this->peekTexture()->mipmapped() : fMipmapped;
}

GrTextureType GrTextureProxy::textureType() const { return this->backendFormat().textureType(); }

size_t GrTextureProxy::onUninstantiatedGpuMemorySize() const {
    return GrSurface::ComputeSize(this->backendFormat(),
                                  this->dimensions(),
                                  /*colorSamplesPerPixel=*/1,
                                  this->proxyMipmapped(),
                                  !this->priv().isExact());
}

bool GrTextureProxy::ProxiesAreCompatibleAsDynamicState(const GrSurfaceProxy* first,
                                                        const GrSurfaceProxy* second) {
    return first->backendFormat().textureType() == second->backendFormat().textureType() &&
           first->backendFormat() == second->backendFormat();
}

void GrTextureProxy::setUniqueKey(sk_sp<GrUniquelyKeyedProxyRegistry> uniquelyKeyedProxyRegistry,
                                  const skgpu::UniqueKey& key) {
    SkASSERT(key.isValid());
    SkASSERT(!fUniqueKey.isValid());
    if (fTarget && fSyncTargetKey) {
        if (!fTarget->getUniqueKey().isValid()) {
            fTarget->resourcePriv().setUniqueKey(key);
        }
        SkASSERT(fTarget->getUniqueKey() == key);
    }
    fUniqueKey = key;
    fUniquelyKeyedProxyRegistry = std::move(uniquelyKeyedProxyRegistry);
}

void GrTextureProxy::clearUniqueKey() {
    fUniqueKey.reset();
    fUniquelyKeyedProxyRegistry = nullptr;
}

GrSurfaceProxy::LazySurfaceDesc GrTextureProxy::callbackDesc() const {
    int32_t w = 0, h = 0, fitInt = 0;
    bool fullyLazy = this->isFullyLazy();
    SkISize curDims = fullyLazy ? SkISize{-1, -1} : this->dimensions();
    skia_rs_ganesh_proxy_callback_desc_dims(fullyLazy,
                                            fullyLazy ? false : this->isFunctionallyExact(),
                                            curDims.width(),
                                            curDims.height(),
                                            &w,
                                            &h,
                                            &fitInt);
    return {
            {w, h},
            static_cast<SkBackingFit>(fitInt),
            GrRenderable::kNo,
            fMipmapped,
            1,
            this->backendFormat(),
            this->textureType(),
            this->isProtected(),
            this->isBudgeted(),
            this->getLabel(),
    };
}

#ifdef SK_DEBUG
void GrTextureProxy::onValidateSurface(const GrSurface* surface) {
    SkASSERT(!surface->asRenderTarget());
    SkASSERT(surface->asTexture());
    SkASSERT(skgpu::Mipmapped::kNo == this->proxyMipmapped() ||
             skgpu::Mipmapped::kYes == surface->asTexture()->mipmapped());
    SkASSERT(surface->asTexture()->textureType() == this->textureType());
    GrInternalSurfaceFlags proxyFlags = fSurfaceFlags;
    GrInternalSurfaceFlags surfaceFlags = surface->flags();
    SkASSERT(((int)proxyFlags & kGrInternalTextureFlagsMask) ==
             ((int)surfaceFlags & kGrInternalTextureFlagsMask));
}
#endif

void GrTextureProxy::CacheAccess::setUniqueKey(
        sk_sp<GrUniquelyKeyedProxyRegistry> uniquelyKeyedProxyRegistry,
        const skgpu::UniqueKey& key) {
    fTextureProxy->setUniqueKey(std::move(uniquelyKeyedProxyRegistry), key);
}

// ============================================================================
// 3. GrRenderTargetProxy (`src/gpu/ganesh/GrRenderTargetProxy.cpp`)
// ============================================================================

GrRenderTargetProxy::GrRenderTargetProxy(const GrCaps&,
                                         const GrBackendFormat& format,
                                         SkISize dimensions,
                                         int sampleCount,
                                         SkBackingFit fit,
                                         skgpu::Budgeted budgeted,
                                         GrProtected isProtected,
                                         GrInternalSurfaceFlags surfaceFlags,
                                         UseAllocator useAllocator,
                                         std::string_view label)
        : INHERITED(
                  format, dimensions, fit, budgeted, isProtected, surfaceFlags, useAllocator, label)
        , fSampleCnt(sampleCount)
        , fWrapsVkSecondaryCB(WrapsVkSecondaryCB::kNo) {}

GrRenderTargetProxy::GrRenderTargetProxy(LazyInstantiateCallback&& callback,
                                         const GrBackendFormat& format,
                                         SkISize dimensions,
                                         int sampleCount,
                                         SkBackingFit fit,
                                         skgpu::Budgeted budgeted,
                                         GrProtected isProtected,
                                         GrInternalSurfaceFlags surfaceFlags,
                                         UseAllocator useAllocator,
                                         WrapsVkSecondaryCB wrapsVkSecondaryCB,
                                         std::string_view label)
        : INHERITED(std::move(callback),
                    format,
                    dimensions,
                    fit,
                    budgeted,
                    isProtected,
                    surfaceFlags,
                    useAllocator,
                    label)
        , fSampleCnt(sampleCount)
        , fWrapsVkSecondaryCB(wrapsVkSecondaryCB) {}

GrRenderTargetProxy::GrRenderTargetProxy(sk_sp<GrSurface> surf,
                                         UseAllocator useAllocator,
                                         WrapsVkSecondaryCB wrapsVkSecondaryCB)
        : INHERITED(std::move(surf), SkBackingFit::kExact, useAllocator)
        , fSampleCnt(fTarget->asRenderTarget()->numSamples())
        , fWrapsVkSecondaryCB(wrapsVkSecondaryCB) {
    SkASSERT(!(this->numSamples() <= 1 ||
               fTarget->getContext()->priv().caps()->msaaResolvesAutomatically()) ||
             !this->requiresManualMSAAResolve());
}

int GrRenderTargetProxy::maxWindowRectangles(const GrCaps& caps) const {
    return skia_rs_ganesh_rt_proxy_max_window_rects(this->glRTFBOIDIs0(),
                                                    caps.maxWindowRectangles());
}

bool GrRenderTargetProxy::instantiate(GrResourceProvider* resourceProvider) {
    if (this->isLazy()) {
        return false;
    }
    if (!this->instantiateImpl(
                resourceProvider, fSampleCnt, GrRenderable::kYes, skgpu::Mipmapped::kNo, nullptr)) {
        return false;
    }
    SkASSERT(this->peekRenderTarget());
    SkASSERT(!this->peekTexture());
    return true;
}

bool GrRenderTargetProxy::canUseStencil(const GrCaps& caps) const {
    bool isInstantiated = this->isInstantiated();
    bool targetCanStencil = false;
    if (isInstantiated) {
        GrRenderTarget* rt = this->peekRenderTarget();
        bool useMSAASurface = rt->numSamples() > 1;
        targetCanStencil = rt->getStencilAttachment(useMSAASurface) ||
                           rt->canAttemptStencilAttachment(useMSAASurface);
    }
    return skia_rs_ganesh_rt_proxy_can_use_stencil(
            caps.avoidStencilBuffers(),
            this->wrapsVkSecondaryCB(),
            isInstantiated,
            this->isLazy(),
            this->backendFormat().backend() == GrBackendApi::kOpenGL,
            this->asTextureProxy() != nullptr,
            targetCanStencil);
}

sk_sp<GrSurface> GrRenderTargetProxy::createSurface(GrResourceProvider* resourceProvider) const {
    sk_sp<GrSurface> surface = this->createSurfaceImpl(
            resourceProvider, fSampleCnt, GrRenderable::kYes, skgpu::Mipmapped::kNo);
    if (!surface) {
        return nullptr;
    }
    SkASSERT(surface->asRenderTarget());
    SkASSERT(!surface->asTexture());
    return surface;
}

size_t GrRenderTargetProxy::onUninstantiatedGpuMemorySize() const {
    int colorSamplesPerPixel = skia_rs_ganesh_rt_proxy_uninstantiated_samples(this->numSamples());
    return GrSurface::ComputeSize(this->backendFormat(),
                                  this->dimensions(),
                                  colorSamplesPerPixel,
                                  skgpu::Mipmapped::kNo,
                                  !this->priv().isExact());
}

bool GrRenderTargetProxy::refsWrappedObjects() const {
    if (!this->isInstantiated()) {
        return false;
    }
    return this->peekSurface()->resourcePriv().refsWrappedObjects();
}

GrSurfaceProxy::LazySurfaceDesc GrRenderTargetProxy::callbackDesc() const {
    SkASSERT(!this->isFullyLazy());
    SkASSERT(this->isFunctionallyExact());
    return {
            this->dimensions(),
            SkBackingFit::kExact,
            GrRenderable::kYes,
            skgpu::Mipmapped::kNo,
            this->numSamples(),
            this->backendFormat(),
            GrTextureType::kNone,
            this->isProtected(),
            this->isBudgeted(),
            this->getLabel(),
    };
}

#ifdef SK_DEBUG
void GrRenderTargetProxy::onValidateSurface(const GrSurface* surface) {
    SkASSERT(surface->asRenderTarget());
    SkASSERT(surface->asRenderTarget()->numSamples() == this->numSamples());
    GrInternalSurfaceFlags proxyFlags = fSurfaceFlags;
    GrInternalSurfaceFlags surfaceFlags = surface->flags();
    if (proxyFlags & GrInternalSurfaceFlags::kGLRTFBOIDIs0 && this->numSamples() == 1) {
        surfaceFlags |= GrInternalSurfaceFlags::kGLRTFBOIDIs0;
    }
    SkASSERT(((int)proxyFlags & kGrInternalRenderTargetFlagsMask) ==
             ((int)surfaceFlags & kGrInternalRenderTargetFlagsMask));
    if (proxyFlags & GrInternalSurfaceFlags::kVkRTSupportsInputAttachment) {
        SkASSERT(surfaceFlags & GrInternalSurfaceFlags::kVkRTSupportsInputAttachment);
    }
}
#endif

// ============================================================================
// 4. GrTextureRenderTargetProxy (`src/gpu/ganesh/GrTextureRenderTargetProxy.cpp`)
// ============================================================================

GrTextureRenderTargetProxy::GrTextureRenderTargetProxy(const GrCaps& caps,
                                                       const GrBackendFormat& format,
                                                       SkISize dimensions,
                                                       int sampleCnt,
                                                       skgpu::Mipmapped mipmapped,
                                                       GrMipmapStatus mipmapStatus,
                                                       SkBackingFit fit,
                                                       skgpu::Budgeted budgeted,
                                                       GrProtected isProtected,
                                                       GrInternalSurfaceFlags surfaceFlags,
                                                       UseAllocator useAllocator,
                                                       GrDDLProvider creatingProvider,
                                                       std::string_view label)
        : GrSurfaceProxy(
                  format, dimensions, fit, budgeted, isProtected, surfaceFlags, useAllocator, label)
        , GrRenderTargetProxy(caps,
                              format,
                              dimensions,
                              sampleCnt,
                              fit,
                              budgeted,
                              isProtected,
                              surfaceFlags,
                              useAllocator,
                              label)
        , GrTextureProxy(format,
                         dimensions,
                         mipmapped,
                         mipmapStatus,
                         fit,
                         budgeted,
                         isProtected,
                         surfaceFlags,
                         useAllocator,
                         creatingProvider,
                         label) {
    this->initSurfaceFlags(caps);
}

GrTextureRenderTargetProxy::GrTextureRenderTargetProxy(const GrCaps& caps,
                                                       LazyInstantiateCallback&& callback,
                                                       const GrBackendFormat& format,
                                                       SkISize dimensions,
                                                       int sampleCnt,
                                                       skgpu::Mipmapped mipmapped,
                                                       GrMipmapStatus mipmapStatus,
                                                       SkBackingFit fit,
                                                       skgpu::Budgeted budgeted,
                                                       GrProtected isProtected,
                                                       GrInternalSurfaceFlags surfaceFlags,
                                                       UseAllocator useAllocator,
                                                       GrDDLProvider creatingProvider,
                                                       std::string_view label)
        : GrSurfaceProxy(std::move(callback),
                         format,
                         dimensions,
                         fit,
                         budgeted,
                         isProtected,
                         surfaceFlags,
                         useAllocator,
                         label)
        , GrRenderTargetProxy(LazyInstantiateCallback(),
                              format,
                              dimensions,
                              sampleCnt,
                              fit,
                              budgeted,
                              isProtected,
                              surfaceFlags,
                              useAllocator,
                              WrapsVkSecondaryCB::kNo,
                              label)
        , GrTextureProxy(LazyInstantiateCallback(),
                         format,
                         dimensions,
                         mipmapped,
                         mipmapStatus,
                         fit,
                         budgeted,
                         isProtected,
                         surfaceFlags,
                         useAllocator,
                         creatingProvider,
                         label) {
    this->initSurfaceFlags(caps);
}

GrTextureRenderTargetProxy::GrTextureRenderTargetProxy(sk_sp<GrSurface> surf,
                                                       UseAllocator useAllocator,
                                                       GrDDLProvider creatingProvider)
        : GrSurfaceProxy(surf, SkBackingFit::kExact, useAllocator)
        , GrRenderTargetProxy(surf, useAllocator)
        , GrTextureProxy(surf, useAllocator, creatingProvider) {
    SkASSERT(surf->asTexture());
    SkASSERT(surf->asRenderTarget());
    SkASSERT(fSurfaceFlags == fTarget->flags());
    SkASSERT((this->numSamples() <= 1 ||
              fTarget->getContext()->priv().caps()->msaaResolvesAutomatically()) !=
             this->requiresManualMSAAResolve());
}

void GrTextureRenderTargetProxy::initSurfaceFlags(const GrCaps& caps) {
    SkASSERT(!this->glRTFBOIDIs0());
    if (skia_rs_ganesh_trt_proxy_needs_manual_resolve(
                this->numSamples(), caps.msaaResolvesAutomatically())) {
        fSurfaceFlags |= GrInternalSurfaceFlags::kRequiresManualMSAAResolve;
    }
}

size_t GrTextureRenderTargetProxy::onUninstantiatedGpuMemorySize() const {
    int colorSamplesPerPixel = skia_rs_ganesh_rt_proxy_uninstantiated_samples(this->numSamples());
    return GrSurface::ComputeSize(this->backendFormat(),
                                  this->dimensions(),
                                  colorSamplesPerPixel,
                                  this->proxyMipmapped(),
                                  !this->priv().isExact());
}

bool GrTextureRenderTargetProxy::instantiate(GrResourceProvider* resourceProvider) {
    if (this->isLazy()) {
        return false;
    }
    const skgpu::UniqueKey& key = this->getUniqueKey();
    if (!this->instantiateImpl(resourceProvider,
                               this->numSamples(),
                               GrRenderable::kYes,
                               this->mipmapped(),
                               key.isValid() ? &key : nullptr)) {
        return false;
    }
    if (key.isValid()) {
        SkASSERT(key == this->getUniqueKey());
    }
    SkASSERT(this->peekRenderTarget());
    SkASSERT(this->peekTexture());
    return true;
}

sk_sp<GrSurface> GrTextureRenderTargetProxy::createSurface(
        GrResourceProvider* resourceProvider) const {
    sk_sp<GrSurface> surface = this->createSurfaceImpl(
            resourceProvider, this->numSamples(), GrRenderable::kYes, this->mipmapped());
    if (!surface) {
        return nullptr;
    }
    SkASSERT(surface->asRenderTarget());
    SkASSERT(surface->asTexture());
    return surface;
}

GrSurfaceProxy::LazySurfaceDesc GrTextureRenderTargetProxy::callbackDesc() const {
    int32_t w = 0, h = 0, fitInt = 0;
    bool fullyLazy = this->isFullyLazy();
    SkISize curDims = fullyLazy ? SkISize{-1, -1} : this->dimensions();
    skia_rs_ganesh_proxy_callback_desc_dims(fullyLazy,
                                            fullyLazy ? false : this->isFunctionallyExact(),
                                            curDims.width(),
                                            curDims.height(),
                                            &w,
                                            &h,
                                            &fitInt);
    return {
            {w, h},
            static_cast<SkBackingFit>(fitInt),
            GrRenderable::kYes,
            this->mipmapped(),
            this->numSamples(),
            this->backendFormat(),
            this->textureType(),
            this->isProtected(),
            this->isBudgeted(),
            this->getLabel(),
    };
}

#ifdef SK_DEBUG
void GrTextureRenderTargetProxy::onValidateSurface(const GrSurface* surface) {
    SkASSERT(surface->asTexture());
    SkASSERT(skgpu::Mipmapped::kNo == this->proxyMipmapped() ||
             skgpu::Mipmapped::kYes == surface->asTexture()->mipmapped());
    SkASSERT(surface->asRenderTarget());
    SkASSERT(surface->asRenderTarget()->numSamples() == this->numSamples());
    SkASSERT(surface->asTexture()->textureType() == this->textureType());
    GrInternalSurfaceFlags proxyFlags = fSurfaceFlags;
    GrInternalSurfaceFlags surfaceFlags = surface->flags();
    SkASSERT(!(proxyFlags & GrInternalSurfaceFlags::kReadOnly));
    SkASSERT(!(surfaceFlags & GrInternalSurfaceFlags::kReadOnly));
    SkASSERT(((int)proxyFlags & kGrInternalTextureRenderTargetFlagsMask) ==
             ((int)surfaceFlags & kGrInternalTextureRenderTargetFlagsMask));
    if (proxyFlags & GrInternalSurfaceFlags::kVkRTSupportsInputAttachment) {
        SkASSERT(surfaceFlags & GrInternalSurfaceFlags::kVkRTSupportsInputAttachment);
    }
}
#endif

// ============================================================================
// 5. GrSurfaceProxyView (`src/gpu/ganesh/GrSurfaceProxyView.cpp`)
// ============================================================================

bool GrSurfaceProxyView::operator==(const GrSurfaceProxyView& view) const {
    return skia_rs_ganesh_proxy_views_equal(fProxy->uniqueID().asUInt(),
                                            static_cast<int32_t>(fOrigin),
                                            fSwizzle.asKey(),
                                            view.fProxy->uniqueID().asUInt(),
                                            static_cast<int32_t>(view.fOrigin),
                                            view.fSwizzle.asKey());
}

skgpu::Mipmapped GrSurfaceProxyView::mipmapped() const {
    if (const GrTextureProxy* proxy = this->asTextureProxy()) {
        return proxy->mipmapped();
    }
    return skgpu::Mipmapped::kNo;
}

GrTextureProxy* GrSurfaceProxyView::asTextureProxy() const {
    return fProxy ? fProxy->asTextureProxy() : nullptr;
}

sk_sp<GrTextureProxy> GrSurfaceProxyView::asTextureProxyRef() const {
    return sk_ref_sp<GrTextureProxy>(this->asTextureProxy());
}

GrRenderTargetProxy* GrSurfaceProxyView::asRenderTargetProxy() const {
    return fProxy ? fProxy->asRenderTargetProxy() : nullptr;
}

sk_sp<GrRenderTargetProxy> GrSurfaceProxyView::asRenderTargetProxyRef() const {
    return sk_ref_sp<GrRenderTargetProxy>(this->asRenderTargetProxy());
}

void GrSurfaceProxyView::concatSwizzle(skgpu::Swizzle swizzle) {
    uint16_t key = skia_rs_ganesh_proxy_view_concat_swizzle(fSwizzle.asKey(), swizzle.asKey());
    fSwizzle = swizzle_from_key(key);
}

GrSurfaceProxyView GrSurfaceProxyView::makeSwizzle(skgpu::Swizzle swizzle) const& {
    uint16_t key = skia_rs_ganesh_proxy_view_concat_swizzle(fSwizzle.asKey(), swizzle.asKey());
    return {fProxy, fOrigin, swizzle_from_key(key)};
}

GrSurfaceProxyView GrSurfaceProxyView::makeSwizzle(skgpu::Swizzle swizzle) && {
    uint16_t key = skia_rs_ganesh_proxy_view_concat_swizzle(fSwizzle.asKey(), swizzle.asKey());
    return {std::move(fProxy), fOrigin, swizzle_from_key(key)};
}

void GrSurfaceProxyView::reset() { *this = {}; }

GrSurfaceProxyView GrSurfaceProxyView::Copy(GrRecordingContext* context,
                                            GrSurfaceProxyView src,
                                            skgpu::Mipmapped mipmapped,
                                            SkIRect srcRect,
                                            SkBackingFit fit,
                                            skgpu::Budgeted budgeted,
                                            std::string_view label) {
    auto copy = GrSurfaceProxy::Copy(
            context, src.refProxy(), src.origin(), mipmapped, srcRect, fit, budgeted, label);
    return {std::move(copy), src.origin(), src.swizzle()};
}

GrSurfaceProxyView GrSurfaceProxyView::Copy(GrRecordingContext* rContext,
                                            GrSurfaceProxyView src,
                                            skgpu::Mipmapped mipmapped,
                                            SkBackingFit fit,
                                            skgpu::Budgeted budgeted,
                                            std::string_view label) {
    auto copy = GrSurfaceProxy::Copy(
            rContext, src.refProxy(), src.origin(), mipmapped, fit, budgeted, label);
    return {std::move(copy), src.origin(), src.swizzle()};
}

// ============================================================================
// 6. GrYUVATextureProxies (`src/gpu/ganesh/GrYUVATextureProxies.cpp`)
// ============================================================================

GrYUVATextureProxies::GrYUVATextureProxies(
        const SkYUVAInfo& yuvaInfo,
        SkSpan<sk_sp<GrSurfaceProxy>, SkYUVAInfo::kMaxPlanes> proxies,
        GrSurfaceOrigin textureOrigin)
        : fYUVAInfo(yuvaInfo), fTextureOrigin(textureOrigin) {
    int n = yuvaInfo.numPlanes();
    if (n == 0) {
        *this = {};
        return;
    }
    uint32_t textureChannelMasks[SkYUVAInfo::kMaxPlanes] = {};
    bool present[SkYUVAInfo::kMaxPlanes] = {};
    bool mipped[SkYUVAInfo::kMaxPlanes] = {};
    for (int i = 0; i < n; ++i) {
        present[i] = (proxies[i] != nullptr);
        if (!present[i]) {
            *this = {};
            return;
        }
        textureChannelMasks[i] = proxies[i]->backendFormat().channelMask();
        SkASSERT(proxies[i]->asTextureProxy());
        mipped[i] = (proxies[i]->asTextureProxy()->mipmapped() == skgpu::Mipmapped::kYes);
    }
    fYUVALocations = yuvaInfo.toYUVALocations(textureChannelMasks);
    if (fYUVALocations[0].fPlane < 0) {
        *this = {};
        return;
    }
    bool allMipped = false;
    if (!skia_rs_ganesh_yuva_validate_proxies(
                static_cast<size_t>(n), present, mipped, &allMipped)) {
        *this = {};
        return;
    }
    fMipmapped = allMipped ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;
    for (int i = 0; i < n; ++i) {
        fProxies[i] = std::move(proxies[i]);
    }
    SkASSERT(this->isValid());
}

GrYUVATextureProxies::GrYUVATextureProxies(
        const SkYUVAInfo& yuvaInfo,
        SkSpan<GrSurfaceProxyView, SkYUVAInfo::kMaxPlanes> views,
        SkSpan<const GrColorType, SkYUVAInfo::kMaxPlanes> colorTypes)
        : fYUVAInfo(yuvaInfo) {
    int n = yuvaInfo.numPlanes();
    if (n == 0) {
        *this = {};
        return;
    }
    uint32_t pixmapChannelMasks[SkYUVAInfo::kMaxPlanes] = {};
    bool present[SkYUVAInfo::kMaxPlanes] = {};
    int32_t origins[SkYUVAInfo::kMaxPlanes] = {};
    bool mipped[SkYUVAInfo::kMaxPlanes] = {};
    uint16_t swizzleKeys[SkYUVAInfo::kMaxPlanes] = {};
    for (int i = 0; i < n; ++i) {
        pixmapChannelMasks[i] = GrColorTypeChannelFlags(colorTypes[i]);
        present[i] = static_cast<bool>(views[i]);
        if (present[i]) {
            origins[i] = static_cast<int32_t>(views[i].origin());
            mipped[i] = (views[i].proxy()->asTextureProxy()->mipmapped() == skgpu::Mipmapped::kYes);
            swizzleKeys[i] = views[i].swizzle().asKey();
        }
    }
    bool allMipped = false;
    if (!skia_rs_ganesh_yuva_validate_views(
                static_cast<size_t>(n), present, origins, mipped, &allMipped)) {
        *this = {};
        return;
    }
    fMipmapped = allMipped ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;

    fYUVALocations = yuvaInfo.toYUVALocations(pixmapChannelMasks);
    if (fYUVALocations[0].fPlane < 0) {
        *this = {};
        return;
    }

    int32_t planes[SkYUVAInfo::kYUVAChannelCount];
    int32_t channels[SkYUVAInfo::kYUVAChannelCount];
    for (int i = 0; i < SkYUVAInfo::kYUVAChannelCount; ++i) {
        planes[i] = fYUVALocations[i].fPlane;
        channels[i] = static_cast<int32_t>(fYUVALocations[i].fChannel);
    }
    if (!skia_rs_ganesh_yuva_remap_swizzles(planes, channels, swizzleKeys)) {
        *this = {};
        return;
    }
    for (int i = 0; i < SkYUVAInfo::kYUVAChannelCount; ++i) {
        fYUVALocations[i].fPlane = planes[i];
        fYUVALocations[i].fChannel = static_cast<SkColorChannel>(channels[i]);
    }
    for (int i = 0; i < n; ++i) {
        fProxies[i] = views[i].detachProxy();
    }
    fTextureOrigin = views[0].origin();
    SkASSERT(this->isValid());
}

// ============================================================================
// 7. GrProxyProvider (`src/gpu/ganesh/GrProxyProvider.cpp`)
// ============================================================================

#define PP_ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(fImageContext->priv().singleOwner())

GrProxyProvider::GrProxyProvider(GrImageContext* imageContext)
        : fImageContext(imageContext)
        , fUniquelyKeyedProxyRegistry(new GrUniquelyKeyedProxyRegistry()) {}

GrProxyProvider::~GrProxyProvider() {
    if (this->renderingDirectly()) {
        SkASSERT(!fUniquelyKeyedProxyRegistry->count());
    }
}

bool GrProxyProvider::assignUniqueKeyToProxy(const skgpu::UniqueKey& key, GrTextureProxy* proxy) {
    PP_ASSERT_SINGLE_OWNER
    SkASSERT(key.isValid());
    if (this->isAbandoned() || !proxy) {
        return false;
    }
    SkASSERT(this->isDDLProvider() == proxy->creatingProvider());
#ifdef SK_DEBUG
    if (auto direct = fImageContext->asDirectContext()) {
        GrResourceCache* resourceCache = direct->priv().getResourceCache();
        SkASSERT(!resourceCache->findAndRefUniqueResource(key));
    }
#endif
    proxy->cacheAccess().setUniqueKey(fUniquelyKeyedProxyRegistry, key);
    SkASSERT(proxy->getUniqueKey() == key);
    fUniquelyKeyedProxyRegistry->add(proxy);
    return true;
}

void GrProxyProvider::adoptUniqueKeyFromSurface(GrTextureProxy* proxy, const GrSurface* surf) {
    SkASSERT(surf->getUniqueKey().isValid());
    proxy->cacheAccess().setUniqueKey(fUniquelyKeyedProxyRegistry, surf->getUniqueKey());
    SkASSERT(proxy->getUniqueKey() == surf->getUniqueKey());
    fUniquelyKeyedProxyRegistry->add(proxy);
}

void GrProxyProvider::removeUniqueKeyFromProxy(GrTextureProxy* proxy) {
    PP_ASSERT_SINGLE_OWNER
    SkASSERT(proxy);
    SkASSERT(proxy->getUniqueKey().isValid());
    if (this->isAbandoned()) {
        return;
    }
    this->processInvalidUniqueKey(proxy->getUniqueKey(), proxy, InvalidateGPUResource::kYes);
}

sk_sp<GrTextureProxy> GrProxyProvider::findProxyByUniqueKey(const skgpu::UniqueKey& key) {
    PP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    GrTextureProxy* proxy = fUniquelyKeyedProxyRegistry->find(key);
    return proxy ? sk_ref_sp(proxy) : nullptr;
}

#if defined(GPU_TEST_UTILS)
sk_sp<GrTextureProxy> GrProxyProvider::testingOnly_createInstantiatedProxy(
        SkISize dimensions,
        const GrBackendFormat& format,
        GrRenderable renderable,
        int renderTargetSampleCnt,
        SkBackingFit fit,
        skgpu::Budgeted budgeted,
        GrProtected isProtected) {
    PP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    auto direct = fImageContext->asDirectContext();
    if (!direct || this->caps()->isFormatCompressed(format)) {
        return nullptr;
    }
    GrResourceProvider* resourceProvider = direct->priv().resourceProvider();
    sk_sp<GrTexture> tex;
    if (SkBackingFit::kApprox == fit) {
        tex = resourceProvider->createApproxTexture(dimensions,
                                                    format,
                                                    format.textureType(),
                                                    renderable,
                                                    renderTargetSampleCnt,
                                                    isProtected,
                                                    "InstantiatedProxyViaApproxTexture_Test");
    } else {
        tex = resourceProvider->createTexture(dimensions,
                                              format,
                                              format.textureType(),
                                              renderable,
                                              renderTargetSampleCnt,
                                              skgpu::Mipmapped::kNo,
                                              budgeted,
                                              isProtected,
                                              "InstantiatedProxyViaTexture_Test");
    }
    return tex ? this->createWrapped(std::move(tex), UseAllocator::kYes) : nullptr;
}

sk_sp<GrTextureProxy> GrProxyProvider::testingOnly_createInstantiatedProxy(
        SkISize dimensions,
        GrColorType colorType,
        GrRenderable renderable,
        int renderTargetSampleCnt,
        SkBackingFit fit,
        skgpu::Budgeted budgeted,
        GrProtected isProtected) {
    PP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    auto format = this->caps()->getDefaultBackendFormat(colorType, renderable);
    return this->testingOnly_createInstantiatedProxy(
            dimensions, format, renderable, renderTargetSampleCnt, fit, budgeted, isProtected);
}

sk_sp<GrTextureProxy> GrProxyProvider::testingOnly_createWrapped(sk_sp<GrTexture> tex) {
    return this->createWrapped(std::move(tex), UseAllocator::kYes);
}
#endif

sk_sp<GrTextureProxy> GrProxyProvider::createWrapped(sk_sp<GrTexture> tex,
                                                     UseAllocator useAllocator) {
#ifdef SK_DEBUG
    if (tex->getUniqueKey().isValid()) {
        SkASSERT(!this->findProxyByUniqueKey(tex->getUniqueKey()));
    }
#endif
    if (tex->asRenderTarget()) {
        return sk_sp<GrTextureProxy>(
                new GrTextureRenderTargetProxy(std::move(tex), useAllocator, this->isDDLProvider()));
    }
    return sk_sp<GrTextureProxy>(
            new GrTextureProxy(std::move(tex), useAllocator, this->isDDLProvider()));
}

sk_sp<GrTextureProxy> GrProxyProvider::findOrCreateProxyByUniqueKey(const skgpu::UniqueKey& key,
                                                                    UseAllocator useAllocator) {
    PP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    if (auto result = this->findProxyByUniqueKey(key)) {
        return result;
    }
    auto direct = fImageContext->asDirectContext();
    if (!direct) {
        return nullptr;
    }
    GrResourceCache* resourceCache = direct->priv().getResourceCache();
    GrGpuResource* resource = resourceCache->findAndRefUniqueResource(key);
    if (!resource) {
        return nullptr;
    }
    sk_sp<GrTexture> texture(static_cast<GrSurface*>(resource)->asTexture());
    SkASSERT(texture);
    auto result = this->createWrapped(std::move(texture), useAllocator);
    SkASSERT(result->getUniqueKey() == key);
    SkASSERT(fUniquelyKeyedProxyRegistry->find(key));
    return result;
}

GrSurfaceProxyView GrProxyProvider::findCachedProxyWithColorTypeFallback(
        const skgpu::UniqueKey& key,
        GrSurfaceOrigin origin,
        GrColorType ct,
        int sampleCnt) {
    auto proxy = this->findOrCreateProxyByUniqueKey(key);
    if (!proxy) {
        return {};
    }
    const GrCaps* caps = fImageContext->priv().caps();
    if (proxy->asRenderTargetProxy()) {
        GrBackendFormat expectedFormat;
        std::tie(ct, expectedFormat) = caps->getFallbackColorTypeAndFormat(ct, sampleCnt);
        SkASSERT(expectedFormat == proxy->backendFormat());
    }
    skgpu::Swizzle swizzle = caps->getReadSwizzle(proxy->backendFormat(), ct);
    return {std::move(proxy), origin, swizzle};
}

sk_sp<GrTextureProxy> GrProxyProvider::createProxyFromBitmap(const GrMippedBitmap& bm,
                                                             skgpu::Mipmapped mipmapped,
                                                             SkBackingFit fit,
                                                             skgpu::Budgeted budgeted) {
    PP_ASSERT_SINGLE_OWNER
    SkASSERT(fit == SkBackingFit::kExact || mipmapped == skgpu::Mipmapped::kNo);
    if (this->isAbandoned()) {
        return nullptr;
    }
    SkBitmap bitmap = bm.bitmap();
    if (!SkImageInfoIsValid(bitmap.info())) {
        return nullptr;
    }
    ATRACE_ANDROID_FRAMEWORK("Upload %sTexture [%dx%d]",
                             skgpu::Mipmapped::kYes == mipmapped ? "MipMap " : "",
                             bitmap.width(),
                             bitmap.height());

    SkBitmap copyBitmap = bitmap;
    sk_sp<const SkMipmap> mips = bm.mips();
    if (!this->renderingDirectly() && !bitmap.isImmutable()) {
        copyBitmap.allocPixels();
        if (!bitmap.readPixels(copyBitmap.pixmap())) {
            return nullptr;
        }
        if (mipmapped == skgpu::Mipmapped::kYes && bm.mips()) {
            mips = sk_sp<SkMipmap>(SkMipmap::Build(copyBitmap.pixmap(), nullptr, false));
            if (mips) {
                for (int i = 0; i < mips->countLevels(); ++i) {
                    SkMipmap::Level src, dst;
                    bm.mips()->getLevel(i, &src);
                    mips->getLevel(i, &dst);
                    src.fPixmap.readPixels(dst.fPixmap);
                }
            }
        }
        copyBitmap.setImmutable();
    }

    sk_sp<GrTextureProxy> proxy;
    if (!skia_rs_ganesh_proxy_provider_should_mip_bitmap(
                copyBitmap.width(), copyBitmap.height(), mipmapped == skgpu::Mipmapped::kYes)) {
        proxy = this->createNonMippedProxyFromBitmap(copyBitmap, fit, budgeted);
    } else {
        proxy = this->createMippedProxyFromBitmap(GrMippedBitmap(copyBitmap, mips), budgeted);
    }
    if (!proxy) {
        return nullptr;
    }
    if (auto direct = fImageContext->asDirectContext()) {
        GrResourceProvider* resourceProvider = direct->priv().resourceProvider();
        if (!proxy->priv().doLazyInstantiation(resourceProvider)) {
            return nullptr;
        }
    }
    return proxy;
}

sk_sp<GrTextureProxy> GrProxyProvider::createNonMippedProxyFromBitmap(const SkBitmap& bitmap,
                                                                      SkBackingFit fit,
                                                                      skgpu::Budgeted budgeted) {
    auto dims = bitmap.dimensions();
    auto colorType = SkColorTypeToGrColorType(bitmap.colorType());
    GrBackendFormat format = this->caps()->getDefaultBackendFormat(colorType, GrRenderable::kNo);
    if (!format.isValid()) {
        return nullptr;
    }
    sk_sp<GrTextureProxy> proxy = this->createLazyProxy(
            [bitmap](GrResourceProvider* resourceProvider, const LazySurfaceDesc& desc) {
                SkASSERT(desc.fMipmapped == skgpu::Mipmapped::kNo);
                GrMipLevel mipLevel = {bitmap.getPixels(), bitmap.rowBytes(), nullptr};
                auto ct = SkColorTypeToGrColorType(bitmap.colorType());
                return LazyCallbackResult(resourceProvider->createTexture(desc.fDimensions,
                                                                          desc.fFormat,
                                                                          desc.fTextureType,
                                                                          ct,
                                                                          desc.fRenderable,
                                                                          desc.fSampleCnt,
                                                                          desc.fBudgeted,
                                                                          desc.fFit,
                                                                          desc.fProtected,
                                                                          mipLevel,
                                                                          desc.fLabel));
            },
            format,
            dims,
            skgpu::Mipmapped::kNo,
            GrMipmapStatus::kNotAllocated,
            GrInternalSurfaceFlags::kNone,
            fit,
            budgeted,
            GrProtected::kNo,
            UseAllocator::kYes,
            "ProxyProvider_CreateNonMippedProxyFromBitmap");
    if (!proxy) {
        return nullptr;
    }
    SkASSERT(proxy->dimensions() == bitmap.dimensions());
    return proxy;
}

sk_sp<GrTextureProxy> GrProxyProvider::createMippedProxyFromBitmap(const GrMippedBitmap& bm,
                                                                   skgpu::Budgeted budgeted) {
    SkASSERT(this->caps()->mipmapSupport());
    SkBitmap bitmap = bm.bitmap();
    auto colorType = SkColorTypeToGrColorType(bitmap.colorType());
    GrBackendFormat format = this->caps()->getDefaultBackendFormat(colorType, GrRenderable::kNo);
    if (!format.isValid()) {
        return nullptr;
    }
    sk_sp<const SkMipmap> mipmaps = bm.mips();
    if (!mipmaps) {
        mipmaps.reset(SkMipmap::Build(bitmap.pixmap(), nullptr));
        if (!mipmaps) {
            return nullptr;
        }
    }
    auto dims = bitmap.dimensions();
    sk_sp<GrTextureProxy> proxy = this->createLazyProxy(
            [bitmap, mipmaps](GrResourceProvider* resourceProvider, const LazySurfaceDesc& desc) {
                const int mipLevelCount = mipmaps->countLevels() + 1;
                std::unique_ptr<GrMipLevel[]> texels(new GrMipLevel[mipLevelCount]);
                auto ct = SkColorTypeToGrColorType(bitmap.colorType());
                texels[0].fPixels = bitmap.getPixels();
                texels[0].fRowBytes = bitmap.rowBytes();
                for (int i = 1; i < mipLevelCount; ++i) {
                    SkMipmap::Level generatedMipLevel;
                    mipmaps->getLevel(i - 1, &generatedMipLevel);
                    texels[i].fPixels = generatedMipLevel.fPixmap.addr();
                    texels[i].fRowBytes = generatedMipLevel.fPixmap.rowBytes();
                    SkASSERT(texels[i].fPixels);
                    SkASSERT(generatedMipLevel.fPixmap.colorType() == bitmap.colorType());
                }
                return LazyCallbackResult(resourceProvider->createTexture(desc.fDimensions,
                                                                          desc.fFormat,
                                                                          desc.fTextureType,
                                                                          ct,
                                                                          GrRenderable::kNo,
                                                                          1,
                                                                          desc.fBudgeted,
                                                                          skgpu::Mipmapped::kYes,
                                                                          GrProtected::kNo,
                                                                          texels.get(),
                                                                          desc.fLabel));
            },
            format,
            dims,
            skgpu::Mipmapped::kYes,
            GrMipmapStatus::kValid,
            GrInternalSurfaceFlags::kNone,
            SkBackingFit::kExact,
            budgeted,
            GrProtected::kNo,
            UseAllocator::kYes,
            "ProxyProvider_CreateMippedProxyFromBitmap");
    if (!proxy) {
        return nullptr;
    }
    SkASSERT(proxy->dimensions() == bitmap.dimensions());
    return proxy;
}

sk_sp<GrTextureProxy> GrProxyProvider::createProxy(const GrBackendFormat& format,
                                                   SkISize dimensions,
                                                   GrRenderable renderable,
                                                   int renderTargetSampleCnt,
                                                   skgpu::Mipmapped mipmapped,
                                                   SkBackingFit fit,
                                                   skgpu::Budgeted budgeted,
                                                   GrProtected isProtected,
                                                   std::string_view label,
                                                   GrInternalSurfaceFlags surfaceFlags,
                                                   GrSurfaceProxy::UseAllocator useAllocator) {
    PP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    const GrCaps* caps = this->caps();
    if (caps->isFormatCompressed(format)) {
        return nullptr;
    }

    bool resolvedMip = false;
    uint8_t statusU8 = 0;
    skia_rs_ganesh_proxy_provider_resolve_mipmap(dimensions.width(),
                                                 dimensions.height(),
                                                 mipmapped == skgpu::Mipmapped::kYes,
                                                 &resolvedMip,
                                                 &statusU8);
    mipmapped = resolvedMip ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;
    GrMipmapStatus mipmapStatus = static_cast<GrMipmapStatus>(statusU8);

    if (!caps->validateSurfaceParams(dimensions,
                                     format,
                                     renderable,
                                     renderTargetSampleCnt,
                                     mipmapped,
                                     GrTextureType::k2D)) {
        return nullptr;
    }
    if (renderable == GrRenderable::kYes) {
        renderTargetSampleCnt = caps->getRenderTargetSampleCount(renderTargetSampleCnt, format);
        SkASSERT(renderTargetSampleCnt);
        GrInternalSurfaceFlags extraFlags = caps->getExtraSurfaceFlagsForDeferredRT();
        return sk_sp<GrTextureProxy>(new GrTextureRenderTargetProxy(*caps,
                                                                    format,
                                                                    dimensions,
                                                                    renderTargetSampleCnt,
                                                                    mipmapped,
                                                                    mipmapStatus,
                                                                    fit,
                                                                    budgeted,
                                                                    isProtected,
                                                                    surfaceFlags | extraFlags,
                                                                    useAllocator,
                                                                    this->isDDLProvider(),
                                                                    label));
    }
    return sk_sp<GrTextureProxy>(new GrTextureProxy(format,
                                                    dimensions,
                                                    mipmapped,
                                                    mipmapStatus,
                                                    fit,
                                                    budgeted,
                                                    isProtected,
                                                    surfaceFlags,
                                                    useAllocator,
                                                    this->isDDLProvider(),
                                                    label));
}

sk_sp<GrTextureProxy> GrProxyProvider::createCompressedTextureProxy(
        SkISize dimensions,
        skgpu::Budgeted budgeted,
        skgpu::Mipmapped mipmapped,
        GrProtected isProtected,
        SkTextureCompressionType compressionType,
        sk_sp<SkData> data) {
    PP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    GrBackendFormat format = this->caps()->getBackendFormatFromCompressionType(compressionType);
    if (!this->caps()->isFormatTexturable(format, GrTextureType::k2D)) {
        return nullptr;
    }
    GrMipmapStatus mipmapStatus = (skgpu::Mipmapped::kYes == mipmapped)
                                          ? GrMipmapStatus::kValid
                                          : GrMipmapStatus::kNotAllocated;
    sk_sp<GrTextureProxy> proxy = this->createLazyProxy(
            [data](GrResourceProvider* resourceProvider, const LazySurfaceDesc& desc) {
                return LazyCallbackResult(resourceProvider->createCompressedTexture(
                        desc.fDimensions,
                        desc.fFormat,
                        desc.fBudgeted,
                        desc.fMipmapped,
                        desc.fProtected,
                        data.get(),
                        desc.fLabel));
            },
            format,
            dimensions,
            mipmapped,
            mipmapStatus,
            GrInternalSurfaceFlags::kReadOnly,
            SkBackingFit::kExact,
            skgpu::Budgeted::kYes,
            GrProtected::kNo,
            UseAllocator::kYes,
            "ProxyProvider_CreateCompressedTextureProxy");
    if (!proxy) {
        return nullptr;
    }
    if (auto direct = fImageContext->asDirectContext()) {
        GrResourceProvider* resourceProvider = direct->priv().resourceProvider();
        if (!proxy->priv().doLazyInstantiation(resourceProvider)) {
            return nullptr;
        }
    }
    return proxy;
}

sk_sp<GrTextureProxy> GrProxyProvider::wrapBackendTexture(
        const GrBackendTexture& backendTex,
        GrWrapOwnership ownership,
        GrWrapCacheable cacheable,
        GrIOType ioType,
        sk_sp<skgpu::RefCntedCallback> releaseHelper) {
    SkASSERT(ioType != kWrite_GrIOType);
    if (this->isAbandoned()) {
        return nullptr;
    }
    auto direct = fImageContext->asDirectContext();
    if (!direct) {
        return nullptr;
    }
    GrResourceProvider* resourceProvider = direct->priv().resourceProvider();
    sk_sp<GrTexture> tex =
            resourceProvider->wrapBackendTexture(backendTex, ownership, cacheable, ioType);
    if (!tex) {
        return nullptr;
    }
    if (releaseHelper) {
        tex->setRelease(std::move(releaseHelper));
    }
    SkASSERT(!tex->asRenderTarget());
    SkASSERT(GrBudgetedType::kBudgeted != tex->resourcePriv().budgetedType());
    return sk_sp<GrTextureProxy>(
            new GrTextureProxy(std::move(tex), UseAllocator::kNo, this->isDDLProvider()));
}

sk_sp<GrTextureProxy> GrProxyProvider::wrapCompressedBackendTexture(
        const GrBackendTexture& beTex,
        GrWrapOwnership ownership,
        GrWrapCacheable cacheable,
        sk_sp<skgpu::RefCntedCallback> releaseHelper) {
    if (this->isAbandoned()) {
        return nullptr;
    }
    auto direct = fImageContext->asDirectContext();
    if (!direct) {
        return nullptr;
    }
    GrResourceProvider* resourceProvider = direct->priv().resourceProvider();
    sk_sp<GrTexture> tex =
            resourceProvider->wrapCompressedBackendTexture(beTex, ownership, cacheable);
    if (!tex) {
        return nullptr;
    }
    if (releaseHelper) {
        tex->setRelease(std::move(releaseHelper));
    }
    SkASSERT(!tex->asRenderTarget());
    SkASSERT(GrBudgetedType::kBudgeted != tex->resourcePriv().budgetedType());
    return sk_sp<GrTextureProxy>(
            new GrTextureProxy(std::move(tex), UseAllocator::kNo, this->isDDLProvider()));
}

sk_sp<GrTextureProxy> GrProxyProvider::wrapRenderableBackendTexture(
        const GrBackendTexture& backendTex,
        int sampleCnt,
        GrWrapOwnership ownership,
        GrWrapCacheable cacheable,
        sk_sp<skgpu::RefCntedCallback> releaseHelper) {
    if (this->isAbandoned()) {
        return nullptr;
    }
    auto direct = fImageContext->asDirectContext();
    if (!direct) {
        return nullptr;
    }
    const GrCaps* caps = this->caps();
    GrResourceProvider* resourceProvider = direct->priv().resourceProvider();
    sampleCnt = caps->getRenderTargetSampleCount(
            sampleCnt, backendTex.getBackendFormat(), backendTex.dimensions());
    if (!sampleCnt) {
        return nullptr;
    }
    sk_sp<GrTexture> tex = resourceProvider->wrapRenderableBackendTexture(
            backendTex, sampleCnt, ownership, cacheable);
    if (!tex) {
        return nullptr;
    }
    if (releaseHelper) {
        tex->setRelease(std::move(releaseHelper));
    }
    SkASSERT(tex->asRenderTarget());
    SkASSERT(GrBudgetedType::kBudgeted != tex->resourcePriv().budgetedType());
    return sk_sp<GrTextureProxy>(new GrTextureRenderTargetProxy(
            std::move(tex), UseAllocator::kNo, this->isDDLProvider()));
}

GrResourceProvider* GrProxyProvider::resourceProvider() const {
    GrDirectContext* direct = fImageContext->asDirectContext();
    return direct ? direct->priv().resourceProvider() : nullptr;
}

sk_sp<GrSurfaceProxy> GrProxyProvider::wrapBackendRenderTarget(
        const GrBackendRenderTarget& backendRT,
        sk_sp<skgpu::RefCntedCallback> releaseHelper) {
    if (this->isAbandoned()) {
        return nullptr;
    }
    auto direct = fImageContext->asDirectContext();
    if (!direct) {
        return nullptr;
    }
    GrResourceProvider* resourceProvider = direct->priv().resourceProvider();
    sk_sp<GrRenderTarget> rt = resourceProvider->wrapBackendRenderTarget(backendRT);
    if (!rt) {
        return nullptr;
    }
    if (releaseHelper) {
        rt->setRelease(std::move(releaseHelper));
    }
    SkASSERT(!rt->asTexture());
    SkASSERT(!rt->getUniqueKey().isValid());
    SkASSERT(GrBudgetedType::kBudgeted != rt->resourcePriv().budgetedType());
    return sk_sp<GrRenderTargetProxy>(
            new GrRenderTargetProxy(std::move(rt), UseAllocator::kNo, {}));
}

sk_sp<GrTextureProxy> GrProxyProvider::CreatePromiseProxy(
        GrContextThreadSafeProxy* threadSafeProxy,
        LazyInstantiateCallback&& callback,
        const GrBackendFormat& format,
        SkISize dimensions,
        skgpu::Mipmapped mipmapped) {
    bool abandoned = threadSafeProxy->priv().abandoned();
    SkASSERT(abandoned || (dimensions.fWidth <= 0 && dimensions.fHeight <= 0) ||
             (dimensions.fWidth > 0 && dimensions.fHeight > 0));
    uint8_t statusU8 = 0;
    if (!skia_rs_ganesh_proxy_provider_validate_promise(
                abandoned,
                dimensions.width(),
                dimensions.height(),
                abandoned ? 0 : threadSafeProxy->priv().caps()->maxTextureSize(),
                !abandoned && threadSafeProxy->priv().caps()->isFormatTexturable(
                                      format, format.textureType()),
                mipmapped == skgpu::Mipmapped::kYes,
                &statusU8)) {
        return nullptr;
    }
    auto proxy = sk_sp<GrTextureProxy>(new GrTextureProxy(std::move(callback),
                                                          format,
                                                          dimensions,
                                                          mipmapped,
                                                          static_cast<GrMipmapStatus>(statusU8),
                                                          SkBackingFit::kExact,
                                                          skgpu::Budgeted::kNo,
                                                          GrProtected::kNo,
                                                          GrInternalSurfaceFlags::kReadOnly,
                                                          GrSurfaceProxy::UseAllocator::kYes,
                                                          GrDDLProvider::kYes,
                                                          "PromiseProxy"));
    proxy->priv().setIsPromiseProxy();
    return proxy;
}

sk_sp<GrTextureProxy> GrProxyProvider::createLazyProxy(LazyInstantiateCallback&& callback,
                                                       const GrBackendFormat& format,
                                                       SkISize dimensions,
                                                       skgpu::Mipmapped mipmapped,
                                                       GrMipmapStatus mipmapStatus,
                                                       GrInternalSurfaceFlags surfaceFlags,
                                                       SkBackingFit fit,
                                                       skgpu::Budgeted budgeted,
                                                       GrProtected isProtected,
                                                       GrSurfaceProxy::UseAllocator useAllocator,
                                                       std::string_view label) {
    PP_ASSERT_SINGLE_OWNER
    bool abandoned = this->isAbandoned();
    if (!skia_rs_ganesh_proxy_provider_validate_lazy(
                abandoned,
                format.isValid(),
                !abandoned && format.backend() == fImageContext->backend(),
                dimensions.width(),
                dimensions.height(),
                abandoned ? 0 : this->caps()->maxTextureSize())) {
        return nullptr;
    }
    SkASSERT((dimensions.fWidth <= 0 && dimensions.fHeight <= 0) ||
             (dimensions.fWidth > 0 && dimensions.fHeight > 0));
    return sk_sp<GrTextureProxy>(new GrTextureProxy(std::move(callback),
                                                    format,
                                                    dimensions,
                                                    mipmapped,
                                                    mipmapStatus,
                                                    fit,
                                                    budgeted,
                                                    isProtected,
                                                    surfaceFlags,
                                                    useAllocator,
                                                    this->isDDLProvider(),
                                                    label));
}

sk_sp<GrRenderTargetProxy> GrProxyProvider::createLazyRenderTargetProxy(
        LazyInstantiateCallback&& callback,
        const GrBackendFormat& format,
        SkISize dimensions,
        int sampleCnt,
        GrInternalSurfaceFlags surfaceFlags,
        const TextureInfo* textureInfo,
        GrMipmapStatus mipmapStatus,
        SkBackingFit fit,
        skgpu::Budgeted budgeted,
        GrProtected isProtected,
        bool wrapsVkSecondaryCB,
        UseAllocator useAllocator) {
    PP_ASSERT_SINGLE_OWNER
    bool abandoned = this->isAbandoned();
    if (!skia_rs_ganesh_proxy_provider_validate_lazy_rt(
                abandoned,
                dimensions.width(),
                dimensions.height(),
                abandoned ? 0 : this->caps()->maxRenderTargetSize())) {
        return nullptr;
    }
    SkASSERT((dimensions.fWidth <= 0 && dimensions.fHeight <= 0) ||
             (dimensions.fWidth > 0 && dimensions.fHeight > 0));

    if (textureInfo) {
        SkASSERT(!wrapsVkSecondaryCB);
        return sk_sp<GrRenderTargetProxy>(new GrTextureRenderTargetProxy(
                *this->caps(),
                std::move(callback),
                format,
                dimensions,
                sampleCnt,
                textureInfo->fMipmapped,
                mipmapStatus,
                fit,
                budgeted,
                isProtected,
                surfaceFlags,
                useAllocator,
                this->isDDLProvider(),
                "TextureRenderTarget_LazyRenderTargetProxy"));
    }

    GrRenderTargetProxy::WrapsVkSecondaryCB vkSCB =
            wrapsVkSecondaryCB ? GrRenderTargetProxy::WrapsVkSecondaryCB::kYes
                               : GrRenderTargetProxy::WrapsVkSecondaryCB::kNo;
    return sk_sp<GrRenderTargetProxy>(
            new GrRenderTargetProxy(std::move(callback),
                                    format,
                                    dimensions,
                                    sampleCnt,
                                    fit,
                                    budgeted,
                                    isProtected,
                                    surfaceFlags,
                                    useAllocator,
                                    vkSCB,
                                    "RenderTargetProxy_LazyRenderTargetProxy"));
}

sk_sp<GrTextureProxy> GrProxyProvider::MakeFullyLazyProxy(LazyInstantiateCallback&& callback,
                                                          const GrBackendFormat& format,
                                                          GrRenderable renderable,
                                                          int renderTargetSampleCnt,
                                                          GrProtected isProtected,
                                                          const GrCaps& caps,
                                                          UseAllocator useAllocator) {
    if (!format.isValid()) {
        return nullptr;
    }
    SkASSERT(renderTargetSampleCnt == 1 || renderable == GrRenderable::kYes);
    GrInternalSurfaceFlags surfaceFlags = caps.getExtraSurfaceFlagsForDeferredRT();
    static constexpr SkISize kLazyDims = {-1, -1};
    if (GrRenderable::kYes == renderable) {
        return sk_sp<GrTextureProxy>(
                new GrTextureRenderTargetProxy(caps,
                                               std::move(callback),
                                               format,
                                               kLazyDims,
                                               renderTargetSampleCnt,
                                               skgpu::Mipmapped::kNo,
                                               GrMipmapStatus::kNotAllocated,
                                               SkBackingFit::kApprox,
                                               skgpu::Budgeted::kYes,
                                               isProtected,
                                               surfaceFlags,
                                               useAllocator,
                                               GrDDLProvider::kNo,
                                               "TextureRenderTarget_FullyLazyProxy"));
    }
    return sk_sp<GrTextureProxy>(new GrTextureProxy(std::move(callback),
                                                    format,
                                                    kLazyDims,
                                                    skgpu::Mipmapped::kNo,
                                                    GrMipmapStatus::kNotAllocated,
                                                    SkBackingFit::kApprox,
                                                    skgpu::Budgeted::kYes,
                                                    isProtected,
                                                    surfaceFlags,
                                                    useAllocator,
                                                    GrDDLProvider::kNo,
                                                    "Texture_FullyLazyProxy"));
}

void GrProxyProvider::processInvalidUniqueKey(const skgpu::UniqueKey& key,
                                              GrTextureProxy* proxy,
                                              InvalidateGPUResource invalidateGPUResource) {
    SkASSERT(key.isValid());
    if (!proxy) {
        proxy = fUniquelyKeyedProxyRegistry->find(key);
    }
    SkASSERT(!proxy || proxy->getUniqueKey() == key);

    sk_sp<GrGpuResource> invalidGpuResource;
    if (InvalidateGPUResource::kYes == invalidateGPUResource) {
        if (auto direct = fImageContext->asDirectContext()) {
            GrResourceProvider* resourceProvider = direct->priv().resourceProvider();
            invalidGpuResource = resourceProvider->findByUniqueKey<GrGpuResource>(key);
        }
        SkASSERT(!invalidGpuResource || invalidGpuResource->getUniqueKey() == key);
    }
    if (proxy) {
        fUniquelyKeyedProxyRegistry->deregisterUniqueKey(key);
        proxy->cacheAccess().clearUniqueKey();
    }
    if (invalidGpuResource) {
        invalidGpuResource->resourcePriv().removeUniqueKey();
    }
}

GrDDLProvider GrProxyProvider::isDDLProvider() const {
    return fImageContext->asDirectContext() ? GrDDLProvider::kNo : GrDDLProvider::kYes;
}

uint32_t GrProxyProvider::contextID() const { return fImageContext->priv().contextID(); }

const GrCaps* GrProxyProvider::caps() const { return fImageContext->priv().caps(); }

sk_sp<const GrCaps> GrProxyProvider::refCaps() const { return fImageContext->priv().refCaps(); }

bool GrProxyProvider::isAbandoned() const { return fImageContext->priv().abandoned(); }

bool GrProxyProvider::renderingDirectly() const { return fImageContext->asDirectContext(); }
