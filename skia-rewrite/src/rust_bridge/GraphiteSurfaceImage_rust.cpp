/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.24 (`skia-rs-graphite-device`),
// covering: Surface_Graphite, Image_Base_Graphite, Image_Graphite, Image_YUVA_Graphite,
//           ImageFactories, SpecialImage_Graphite, TextureUtils.

#include "src/gpu/graphite/Image_Base_Graphite.h"
#include "src/gpu/graphite/Image_Graphite.h"
#include "src/gpu/graphite/Image_YUVA_Graphite.h"
#include "src/gpu/graphite/SpecialImage_Graphite.h"
#include "src/gpu/graphite/Surface_Graphite.h"
#include "src/gpu/graphite/TextureUtils.h"

#include "include/codec/SkEncodedOrigin.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkCapabilities.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkImage.h"
#include "include/core/SkPaint.h"
#include "include/core/SkRecorder.h"
#include "include/core/SkSpan.h"
#include "include/core/SkSurface.h"
#include "include/core/SkYUVAInfo.h"
#include "include/core/SkYUVAPixmaps.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/GraphiteTypes.h"
#include "include/gpu/graphite/Image.h"
#include "include/gpu/graphite/ImageProvider.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/gpu/graphite/Recording.h"
#include "include/gpu/graphite/Surface.h"
#include "include/gpu/graphite/YUVABackendTextures.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkPixelStorage.h"
#include "include/private/SkTArray.h"
#include "src/core/SkBlurEngine.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkDevice.h"
#include "src/core/SkImageFilterCache.h"
#include "src/core/SkImageFilterTypes.h"
#include "src/core/SkImageFilter_Base.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkSamplingPriv.h"
#include "src/core/SkSpecialImage.h"
#include "src/core/SkSurfacePriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkYUVAInfoLocation.h"
#include "src/gpu/BlurUtils.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/Device.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureProxyView.h"
#include "src/gpu/graphite/buffer/Buffer.h"
#include "src/gpu/graphite/draw/DrawContext.h"
#include "src/gpu/graphite/task/CopyTask.h"
#include "src/gpu/graphite/task/SynchronizeToCpuTask.h"
#include "src/gpu/graphite/task/Task.h"
#include "src/gpu/graphite/task/UploadTask.h"
#include "src/image/SkImage_Base.h"
#include "src/image/SkImage_Lazy.h"
#include "src/image/SkImage_Picture.h"
#include "src/image/SkImage_Raster.h"
#include "src/rust_bridge/gen/skia_rs_graphite_device.h"
#include "src/shaders/SkImageShader.h"

#if defined(GPU_TEST_UTILS)
#include "src/gpu/graphite/ContextPriv.h"
#endif

#include <array>
#include <cstdint>
#include <string>
#include <vector>

namespace {

#ifndef SKIA_RS_U_FfiISize_anonymous_to_rs_isize_SkISize_f66906
#define SKIA_RS_U_FfiISize_anonymous_to_rs_isize_SkISize_f66906
inline FfiISize to_rs_isize(SkISize s) { return {s.width(), s.height()}; }
#endif
#ifndef SKIA_RS_U_FfiIRect_anonymous_to_rs_irect_SkIRect_737495
#define SKIA_RS_U_FfiIRect_anonymous_to_rs_irect_SkIRect_737495
inline FfiIRect to_rs_irect(SkIRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif

inline skgpu::Swizzle swizzle_from_key(uint16_t key) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    const char c[4] = {kChars[key & 0xfU], kChars[(key >> 4) & 0xfU],
                       kChars[(key >> 8) & 0xfU], kChars[(key >> 12) & 0xfU]};
    return skgpu::Swizzle(c);
}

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

using SkImages::GraphitePromiseTextureFulfillProc;
using SkImages::GraphitePromiseTextureFulfillContext;
using SkImages::GraphitePromiseTextureReleaseProc;

namespace skgpu::graphite {

// ============================================================================
// Surface_Graphite.cpp
// ============================================================================

Surface::Surface(sk_sp<Device> device)
        : SkSurface_Base(device->width(), device->height(), &device->surfaceProps(),
                         device->target().refProxy())
        , fDevice(std::move(device))
        , fImageView(Image::WrapDevice(fDevice)) {}

Surface::~Surface() { fDevice->setImmutable(); }
SkImageInfo Surface::imageInfo() const { return fDevice->imageInfo(); }
Recorder* Surface::onGetRecorder() const { return fDevice->recorder(); }
SkRecorder* Surface::onGetBaseRecorder() const { return fDevice->recorder(); }
const TextureProxyView& Surface::target() const { return fDevice->target(); }
SkCanvas* Surface::onNewCanvas() { return new SkCanvas(fDevice); }
sk_sp<SkSurface> Surface::onNewSurface(const SkImageInfo& ii) { return fDevice->makeSurface(ii, this->props()); }
sk_sp<SkImage> Surface::onNewImageSnapshot(const SkIRect* subset) {
    return this->makeImageCopy(subset, fDevice->target().mipmapped());
}

sk_sp<Image> Surface::asImage() const {
    if (this->hasCachedImage()) {
        SKIA_LOG_W("Intermingling makeImageSnapshot and asImage calls may produce "
                   "unexpected results. Please use either the old _or_ new API.");
    }
    return fImageView;
}

sk_sp<Image> Surface::asImage(SkColorType ct, SkAlphaType at) const {
    if (ct == fImageView->colorType() && at == fImageView->alphaType()) return fImageView;
    return Image::WrapDevice(fDevice, SkColorInfo{ct, at, fDevice->imageInfo().refColorSpace()});
}

sk_sp<SkImage> Surface::onMakeTemporaryImage() { return this->asImage(); }

sk_sp<Image> Surface::makeImageCopy(const SkIRect* subset, Mipmapped mipmapped) const {
    if (this->hasCachedImage()) {
        SKIA_LOG_W("Intermingling makeImageSnapshot and asImage calls may produce "
                   "unexpected results. Please use either the old _or_ new API.");
    }
    SkIRect srcRect = subset ? *subset : SkIRect::MakeSize(this->imageInfo().dimensions());
    return fDevice->makeImageCopy(srcRect, Budgeted::kNo, mipmapped, SkBackingFit::kExact);
}

void Surface::onWritePixels(const SkPixmap& pixmap, int x, int y) { fDevice->writePixels(pixmap, x, y); }
bool Surface::onCopyOnWrite(ContentChangeMode) { return true; }

void Surface::onAsyncRescaleAndReadPixels(const SkImageInfo&, SkIRect, RescaleGamma, RescaleMode,
                                          ReadPixelsCallback cb, ReadPixelsContext ctx) { cb(ctx, nullptr); }
void Surface::onAsyncRescaleAndReadPixelsYUV420(SkYUVColorSpace, bool, sk_sp<SkColorSpace>,
                                                SkIRect, SkISize, RescaleGamma, RescaleMode,
                                                ReadPixelsCallback cb, ReadPixelsContext ctx) { cb(ctx, nullptr); }

sk_sp<const SkCapabilities> Surface::onCapabilities() {
    return fDevice->recorder()->priv().caps()->capabilities();
}
void Surface::flushToDrawContext(DrawContext* dc) { this->fDevice->flushPendingWork(dc); }

sk_sp<Surface> Surface::Make(Recorder* recorder, const SkImageInfo& info, std::string_view label,
                             Budgeted budgeted, Mipmapped mipmapped, SkBackingFit backingFit,
                             const SkSurfaceProps* props, LoadOp initialLoadOp,
                             bool registerWithRecorder, bool allowUnpremul) {
    sk_sp<Device> device = Device::Make(
            recorder, info, budgeted, mipmapped, backingFit, SkSurfacePropsCopyOrDefault(props),
            initialLoadOp, label, registerWithRecorder, allowUnpremul);
    if (!device) return nullptr;
    SkASSERT(budgeted == Budgeted::kYes || device->target().proxy()->isInstantiated());
    return sk_make_sp<Surface>(std::move(device));
}

void Flush(sk_sp<SkSurface> surface) { Flush(surface.get()); }
void Flush(SkSurface* surface) {
    if (!surface || !asSB(surface)->isGraphiteBacked()) return;
    auto* gs = static_cast<Surface*>(surface);
    gs->fDevice->flushPendingWork(nullptr);
    gs->fDevice->resetStorageCache();
}

// ============================================================================
// Image_Base_Graphite.cpp
// ============================================================================

Image_Base::Image_Base(const SkImageInfo& info, uint32_t uniqueID, sk_sp<SkPixelStorage> storage)
        : SkImage_Base(info, uniqueID, std::move(storage)) {}
Image_Base::~Image_Base() = default;

void Image_Base::linkDevices(const Image_Base* other) {
    SkASSERT(other);
    SkAutoSpinlock lock{other->fDeviceLinkLock};
    for (const auto& d : other->fLinkedDevices) this->linkDevice(d);
}

void Image_Base::linkDevice(sk_sp<Device> device) {
    SkAutoSpinlock lock{fDeviceLinkLock};
    fLinkedDevices.push_back(std::move(device));
}

void Image_Base::notifyInUse(Recorder* recorder, DrawContext* dc, bool unlinkDevices) const {
    SkASSERT(recorder && (!dc || !unlinkDevices));
    SkAutoSpinlock lock{fDeviceLinkLock};
    if (fLinkedDevices.empty()) return;
    int emptyCount = 0;
    for (sk_sp<Device>& d : fLinkedDevices) {
        if (!d || d->notifyInUse(recorder, dc) || unlinkDevices) {
            SkASSERT(!d || !unlinkDevices || !d->recorder());
            d.reset();
            emptyCount++;
        }
    }
    if (emptyCount == fLinkedDevices.size()) fLinkedDevices.clear();
}

bool Image_Base::isDynamic() const {
    SkAutoSpinlock lock{fDeviceLinkLock};
    int emptyCount = 0;
    if (!fLinkedDevices.empty()) {
        for (sk_sp<Device>& d : fLinkedDevices) {
            if (!d || !d->recorder() || d->unique()) { d.reset(); emptyCount++; }
        }
        if (emptyCount == fLinkedDevices.size()) {
            fLinkedDevices.clear();
            emptyCount = 0;
        }
    }
    return emptyCount > 0;
}

namespace {
std::string get_chained_label(const Image_Base* img, const char* forEmpty, const char* forConcat) {
    SkASSERT(img && !img->textureProxyViews().empty() && img->textureProxyViews()[0].proxy());
    return rust_chained_label(img->textureProxyViews()[0].proxy()->label(), forEmpty, forConcat);
}
}  // namespace

sk_sp<Image_Base> Image_Base::makeNonBudgeted(Recorder* recorder) {
    bool needsInst = false;
    for (TextureProxyView& v : this->textureProxyViews()) {
        if (v.proxy()->isInstantiated()) {
            const Texture* t = v.proxy()->texture();
            if (t->budgeted() != Budgeted::kNo || t->shareable() != Shareable::kNo) {
                return this->copyImage(recorder, this->bounds(), Budgeted::kNo,
                                       this->hasMipmaps() ? Mipmapped::kYes : Mipmapped::kNo,
                                       SkBackingFit::kExact,
                                       get_chained_label(this, "NonBudgeted", "_NonBudgeted"));
            }
        } else {
            needsInst = true;
        }
    }
    if (needsInst) {
        for (TextureProxyView& v : this->textureProxyViews()) {
            if (!v.proxy()->isInstantiated()) {
                v.proxy()->setBudgeted(Budgeted::kNo);
                if (!v.proxy()->instantiate(recorder->priv().resourceProvider())) return nullptr;
            }
        }
        this->unlinkDevices(recorder);
    }
    SkASSERT(!this->isDynamic());
    return sk_ref_sp(this);
}

sk_sp<Image> Image_Base::copyImage(Recorder* recorder, const SkIRect& subset, Budgeted budgeted,
                                   Mipmapped mipmapped, SkBackingFit fit, std::string_view label) const {
    return CopyAsDraw(recorder, nullptr, this, subset, this->imageInfo().colorInfo(),
                      budgeted, mipmapped, fit, label);
}

sk_sp<SkImage> Image_Base::onMakeSubset(SkRecorder* recorder, const SkIRect& subset,
                                        RequiredProperties props) const {
    auto* r = AsGraphiteRecorder(recorder);
    if (!r) return nullptr;
    if (skia_rs_graphite_device_can_return_self_for_subset(
                to_rs_irect(this->bounds()), to_rs_irect(subset),
                props.fMipmapped, this->hasMipmaps(), this->isDynamic())) {
        return sk_ref_sp(this);
    }
    return this->copyImage(r, subset, Budgeted::kNo,
                           props.fMipmapped ? Mipmapped::kYes : Mipmapped::kNo,
                           SkBackingFit::kExact,
                           get_chained_label(this, "ImageSubsetTexture", "_Subset"));
}

sk_sp<SkSurface> Image_Base::onMakeSurface(SkRecorder* recorder, const SkImageInfo& info) const {
    auto* r = AsGraphiteRecorder(recorder);
    return r ? SkSurfaces::RenderTarget(r, info) : nullptr;
}

sk_sp<SkImage> Image_Base::makeColorTypeAndColorSpace(SkRecorder* recorder, SkColorType targetCT,
                                                      sk_sp<SkColorSpace> targetCS,
                                                      RequiredProperties props) const {
    auto* r = AsGraphiteRecorder(recorder);
    if (!r) return nullptr;
    SkColorInfo dstCI{targetCT, this->alphaType(), std::move(targetCS)};
    if (this->imageInfo().colorInfo() == dstCI && !this->isDynamic()) return sk_ref_sp(this);
    return CopyAsDraw(r, nullptr, this, this->bounds(), dstCI, Budgeted::kNo,
                      props.fMipmapped ? Mipmapped::kYes : Mipmapped::kNo, SkBackingFit::kExact,
                      get_chained_label(this, "ImageMakeCTandCSTexture", "_CTandCSConversion"));
}

void Image_Base::onAsyncRescaleAndReadPixels(const SkImageInfo&, SkIRect, RescaleGamma, RescaleMode,
                                             ReadPixelsCallback cb, ReadPixelsContext ctx) const {
    SKIA_LOG_W("Cannot use Ganesh async API with Graphite-backed image, use API on Context");
    cb(ctx, nullptr);
}
void Image_Base::onAsyncRescaleAndReadPixelsYUV420(SkYUVColorSpace, bool, sk_sp<SkColorSpace>,
                                                   const SkIRect, const SkISize, RescaleGamma,
                                                   RescaleMode, ReadPixelsCallback cb,
                                                   ReadPixelsContext ctx) const {
    SKIA_LOG_W("Cannot use Ganesh async API with Graphite-backed image, use API on Context");
    cb(ctx, nullptr);
}

// ============================================================================
// Image_Graphite.cpp
// ============================================================================

Image::Image(TextureProxyView view, const SkColorInfo& info)
        : Image_Base(SkImageInfo::Make(view.proxy()->dimensions(), info),
                     kNeedNewImageUniqueID, view.refProxy())
        , fTextureProxyView(std::move(view)) {}
Image::~Image() = default;

sk_sp<Image> Image::WrapDevice(sk_sp<Device> device, std::optional<SkColorInfo> overrideInfo) {
    TextureProxyView view = device->target();
    if (!view || !device->isTexturable()) return nullptr;
    if (overrideInfo.has_value()) {
        FfiSwizzleResult res = skia_rs_graphite_device_validate_wrap_device_override(
                static_cast<int32_t>(overrideInfo->colorType()),
                static_cast<int32_t>(overrideInfo->alphaType()),
                static_cast<int32_t>(device->imageInfo().alphaType()),
                static_cast<uint8_t>(view.proxy()->format()));
        if (!res.valid) return nullptr;
        view = view.replaceSwizzle(swizzle_from_key(res.swizzle_key));
    } else {
        overrideInfo = device->imageInfo().colorInfo();
    }
    sk_sp<Image> img = sk_make_sp<Image>(std::move(view), *overrideInfo);
    img->linkDevice(std::move(device));
    return img;
}

sk_sp<Image> Image::Copy(Recorder* recorder, DrawContext* dc, const TextureProxyView& srcView,
                         const SkColorInfo& srcCI, const SkIRect& subset, Budgeted budgeted,
                         Mipmapped mipmapped, SkBackingFit fit, std::string_view label) {
    SkASSERT(!dc || budgeted == Budgeted::kYes);
    SkASSERT(!(mipmapped == Mipmapped::kYes && fit == SkBackingFit::kApprox));
    if (!srcView) return nullptr;
    const Caps* caps = recorder->priv().caps();
    if (!caps->isCopyableSrc(srcView.proxy()->textureInfo())) {
        if (!caps->isTexturable(srcView.proxy()->textureInfo())) return nullptr;
        sk_sp<Image> srcImg(new Image(srcView, srcCI));
        return CopyAsDraw(recorder, dc, srcImg.get(), subset, srcCI, budgeted, mipmapped, fit, label);
    }

    TextureInfo ti = caps->getTextureInfoForSampledCopy(srcView.proxy()->textureInfo(), mipmapped);
    sk_sp<TextureProxy> dst = TextureProxy::Make(
            caps, recorder->priv().resourceProvider(),
            fit == SkBackingFit::kApprox ? GetApproxSize(subset.size()) : subset.size(),
            ti, budgeted, label);
    if (!dst) return nullptr;
    dst->setProvenance(SkPixelStorage::Provenance::Copy(
            srcView.proxy()->getPixelStorageId(), srcView.proxy()->getContentId()));
    auto copyTask = CopyTextureToTextureTask::Make(srcView.refProxy(), subset, dst, {0, 0});
    if (!copyTask) return nullptr;
    if (dc) dc->recordDependency(std::move(copyTask));
    else    recorder->priv().add(std::move(copyTask));

    if (mipmapped == Mipmapped::kYes && !GenerateMipmaps(recorder, dc, dst)) {
        SKIA_LOG_W("Image::Copy failed to generate mipmaps");
        return nullptr;
    }
    return sk_sp<Image>(new Image({std::move(dst), srcView.swizzle()}, srcCI));
}

size_t Image::textureSize() const {
    const TextureProxy* p = fTextureProxyView.proxy();
    if (!p) return 0;
    return p->texture() ? p->texture()->gpuMemorySize() : p->uninstantiatedGpuMemorySize();
}

sk_sp<Image> Image::copyImage(Recorder* recorder, const SkIRect& subset, Budgeted budgeted,
                              Mipmapped mipmapped, SkBackingFit fit, std::string_view label) const {
    this->notifyInUse(recorder, nullptr);
    return Image::Copy(recorder, nullptr, fTextureProxyView, this->imageInfo().colorInfo(),
                       subset, budgeted, mipmapped, fit, label);
}

sk_sp<SkImage> Image::onReinterpretColorSpace(sk_sp<SkColorSpace> newCS) const {
    sk_sp<Image> view = sk_make_sp<Image>(
            fTextureProxyView, this->imageInfo().colorInfo().makeColorSpace(std::move(newCS)));
    view->linkDevices(this);
    return view;
}

#if defined(GPU_TEST_UTILS)
bool Image::readPixelsGraphite(SkRecorder* recorder, const SkPixmap& dst, int srcX, int srcY) const {
    auto* r = AsGraphiteRecorder(recorder);
    if (!r) return false;
    if (Context* ctx = r->priv().context()) {
        std::unique_ptr<Recording> rec = r->snap();
        if (!rec || !ctx->insertRecording({rec.get()})) return false;
        return ctx->priv().readPixels(dst, fTextureProxyView, this->imageInfo(), srcX, srcY);
    }
    return false;
}
#endif

// ============================================================================
// Image_YUVA_Graphite.cpp
// ============================================================================

namespace {
constexpr auto kAssumedColorType = kRGBA_8888_SkColorType;
constexpr int kY = SkYUVAInfo::kY, kU = SkYUVAInfo::kU, kV = SkYUVAInfo::kV, kA = SkYUVAInfo::kA;
inline SkAlphaType yuva_alpha_type(const SkYUVAInfo& y) {
    return y.hasAlpha() ? kPremul_SkAlphaType : kOpaque_SkAlphaType;
}
}  // namespace

Image_YUVA::Image_YUVA(const YUVAProxies& proxies, const SkYUVAInfo& yuvaInfo,
                       sk_sp<SkColorSpace> cs)
        : Image_Base(SkImageInfo::Make(yuvaInfo.dimensions(), kAssumedColorType,
                                       yuva_alpha_type(yuvaInfo), std::move(cs)),
                     kNeedNewImageUniqueID, nullptr)
        , fProxies(std::move(proxies))
        , fYUVAInfo(yuvaInfo)
        , fUVSubsampleFactors(SkYUVAInfo::SubsamplingFactors(yuvaInfo.subsampling())) {
    SkASSERT(fYUVAInfo.isValid());
    for (int i = 0; i < SkYUVAInfo::kYUVAChannelCount; ++i) {
        if (!fProxies[i]) { SkASSERT(i == kA); continue; }
        fPixelStorages.push_back(fProxies[i].refProxy());
        if (fProxies[i].proxy()->mipmapped() == Mipmapped::kNo) fMipmapped = Mipmapped::kNo;
        if (fProxies[i].proxy()->isProtected() == Protected::kYes) fProtected = Protected::kYes;
    }
}
Image_YUVA::~Image_YUVA() = default;

sk_sp<Image_YUVA> Image_YUVA::Make(const Caps* caps, const SkYUVAInfo& yuvaInfo,
                                   SkSpan<TextureProxyView> planes, sk_sp<SkColorSpace> cs) {
    if (!yuvaInfo.isValid() ||
        !SkImageInfoIsValid(SkImageInfo::Make(yuvaInfo.dimensions(), kAssumedColorType,
                                              yuva_alpha_type(yuvaInfo), cs))) {
        return nullptr;
    }
    const int nPlanes = yuvaInfo.numPlanes();
    SkISize planeDims[SkYUVAInfo::kMaxPlanes];
    if (nPlanes != yuvaInfo.planeDimensions(planeDims)) return nullptr;
    uint32_t masks[SkYUVAInfo::kMaxPlanes];
    for (int i = 0; i < nPlanes; ++i) {
        if (!planes[i] || !caps->isTexturable(planes[i].proxy()->textureInfo()) ||
            planes[i].dimensions() != SK_UNSAFE_TODO(planeDims[i])) {
            return nullptr;
        }
        SK_UNSAFE_TODO(masks[i]) = TextureInfoPriv::ChannelMask(planes[i].proxy()->textureInfo());
    }
    auto locs = yuvaInfo.toYUVALocations(masks);
    int expected = 0;
    if (!SkYUVAInfo::YUVALocation::AreValidLocations(locs, &expected) || expected != nPlanes) {
        return nullptr;
    }
    SkISize yDims = yuvaInfo.dimensions();
#if defined(SK_ENABLE_YUVA_PACKED_422)
    if (yuvaInfo.planeConfig() == SkYUVAInfo::PlaneConfig::kYUYV) yDims = SK_UNSAFE_TODO(planeDims[0]);
#endif
    if (planes[locs[kY].fPlane].dimensions() != yDims ||
        planes[locs[kU].fPlane].dimensions() != planes[locs[kV].fPlane].dimensions() ||
        (locs[kA].fPlane >= 0 && planes[locs[kA].fPlane].dimensions() != yuvaInfo.dimensions()) ||
        yuvaInfo.planeSubsamplingFactors(locs[kU].fPlane) !=
                yuvaInfo.planeSubsamplingFactors(locs[kV].fPlane)) {
        return nullptr;
    }

    YUVAProxies chProxies;
    for (int i = 0; i < SkYUVAInfo::kYUVAChannelCount; ++i) {
        auto [plane, ch] = locs[i];
        if (plane >= 0) {
            uint16_t key = skia_rs_graphite_device_yuva_channel_swizzle(
                    planes[plane].swizzle().asKey(),
                    static_cast<uint8_t>(planes[plane].proxy()->format()),
                    static_cast<size_t>(ch));
            chProxies[i] = planes[plane].replaceSwizzle(swizzle_from_key(key));
        } else if (i == kA) {
            chProxies[i] = {};
        } else {
            SKIA_LOG_W("YUVA channel %d does not have a valid location", i);
            return nullptr;
        }
    }
    return sk_sp<Image_YUVA>(new Image_YUVA(std::move(chProxies), yuvaInfo, std::move(cs)));
}

sk_sp<Image_YUVA> Image_YUVA::WrapImages(const Caps* caps, const SkYUVAInfo& yuvaInfo,
                                         SkSpan<const sk_sp<SkImage>> images, sk_sp<SkColorSpace> cs) {
    if (SkTo<int>(images.size()) < yuvaInfo.numPlanes()) return nullptr;
    TextureProxyView planes[SkYUVAInfo::kMaxPlanes];
    for (int i = 0; i < yuvaInfo.numPlanes(); ++i) {
        SK_UNSAFE_TODO(planes[i]) = AsView(images[i]);
        if (SK_UNSAFE_TODO(!planes[i])) return nullptr;
    }
    sk_sp<Image_YUVA> img = Make(caps, yuvaInfo, SkSpan(planes), std::move(cs));
    if (img) {
        for (int i = 0; i < yuvaInfo.numPlanes(); ++i) {
            img->linkDevices(static_cast<Image_Base*>(images[i].get()));
        }
    }
    return img;
}

size_t Image_YUVA::textureSize() const {
    size_t size = 0;
    for (int i = 0; i < SkYUVAInfo::kYUVAChannelCount; ++i) {
        if (!fProxies[i]) continue;
        bool dup = false;
        for (int j = i - 1; j >= 0 && !dup; --j) dup = (fProxies[i].proxy() == fProxies[j].proxy());
        if (!dup) {
            const TextureProxy* p = fProxies[i].proxy();
            size += p->isInstantiated() ? p->texture()->gpuMemorySize()
                                        : p->uninstantiatedGpuMemorySize();
        }
    }
    return size;
}

sk_sp<SkImage> Image_YUVA::onReinterpretColorSpace(sk_sp<SkColorSpace> newCS) const {
    sk_sp<Image_YUVA> view{new Image_YUVA(fProxies, fYUVAInfo, std::move(newCS))};
    view->linkDevices(this);
    return view;
}

// ============================================================================
// SpecialImage_Graphite.cpp
// ============================================================================

class SpecialImage final : public SkSpecialImage {
public:
    SpecialImage(const SkIRect& subset, sk_sp<SkImage> image, const SkSurfaceProps& props)
            : SkSpecialImage(subset, image->uniqueID(), image->imageInfo().colorInfo(), props)
            , fImage(std::move(image)) { SkASSERT(as_IB(fImage)->isGraphiteBacked()); }
    size_t getSize() const override { return fImage->textureSize(); }
    bool isGraphiteBacked() const override { return true; }
    SkISize backingStoreDimensions() const override { return fImage->dimensions(); }
    sk_sp<SkSpecialImage> onMakeBackingStoreSubset(const SkIRect& subset) const override {
        return sk_make_sp<skgpu::graphite::SpecialImage>(subset, fImage, this->props());
    }
    sk_sp<SkImage> asImage() const override { return fImage; }
private:
    sk_sp<SkImage> fImage;
};

// ============================================================================
// TextureUtils.cpp
// ============================================================================

namespace {

inline SkColorInfo make_renderable(const SkColorInfo& src, const SkColorInfo& dst) {
    return dst.makeColorType(static_cast<SkColorType>(skia_rs_graphite_device_renderable_colortype(
                      static_cast<int32_t>(src.colorType()), static_cast<int32_t>(dst.colorType()))))
              .makeAlphaType(static_cast<SkAlphaType>(skia_rs_graphite_device_renderable_alphatype(
                      static_cast<int32_t>(src.alphaType()), static_cast<int32_t>(dst.alphaType()))));
}

inline SkAlphaType final_alphatype(SkAlphaType srcAT, SkAlphaType renderedAT) {
    return static_cast<SkAlphaType>(skia_rs_graphite_device_final_alphatype(
            static_cast<int32_t>(srcAT), static_cast<int32_t>(renderedAT)));
}

bool valid_client_provided_image(const SkImage* client, const SkImage* orig) {
    const bool has = client != nullptr;
    const bool isG = has && as_IB(client)->isGraphiteBacked();
    const bool dims = has && orig->dimensions() == client->dimensions();
    const bool at = has && orig->alphaType() == client->alphaType();
    const uint32_t oCh = SkColorTypeChannelFlags(orig->colorType());
    const uint32_t cCh = has ? SkColorTypeChannelFlags(client->colorType()) : 0;
    const bool topLeft = isG && static_cast<const Image*>(client)->textureProxyView().origin() ==
                                        Origin::kTopLeft;
    bool ok = skia_rs_graphite_device_valid_client_provided_image(
            has, isG, dims, at, oCh, cCh, topLeft);
    if (!ok && isG && dims && at && (oCh & cCh) == oCh && !topLeft) {
        SKIA_LOG_E("Client provided image must have a TopLeft origin.");
    }
    return ok;
}

class PromiseLazyInstantiateCallback {
public:
    PromiseLazyInstantiateCallback(sk_sp<RefCntedCallback> rel,
                                   GraphitePromiseTextureFulfillProc fulfill,
                                   GraphitePromiseTextureFulfillContext ctx,
                                   GraphitePromiseTextureReleaseProc texRel,
                                   std::string_view label)
            : fRel(std::move(rel)), fFulfill(fulfill), fCtx(ctx), fTexRel(texRel), fLabel(label) {}
    PromiseLazyInstantiateCallback(PromiseLazyInstantiateCallback&&) = default;
    PromiseLazyInstantiateCallback(const PromiseLazyInstantiateCallback&) { SkASSERT(false); }
    PromiseLazyInstantiateCallback& operator=(PromiseLazyInstantiateCallback&&) = default;
    PromiseLazyInstantiateCallback& operator=(const PromiseLazyInstantiateCallback&) {
        SkASSERT(false); return *this;
    }
    sk_sp<Texture> operator()(ResourceProvider* rp) {
        auto [bt, relCtx] = fFulfill(fCtx);
        if (!bt.isValid()) {
            SKIA_LOG_W("FulfillProc returned an invalid backend texture");
            return nullptr;
        }
        auto cb = RefCntedCallback::Make(fTexRel, relCtx);
        sk_sp<Texture> tex = rp->createWrappedTexture(bt, std::move(fLabel));
        if (!tex) {
            SKIA_LOG_W("Failed to wrap BackendTexture returned by fulfill proc");
            return nullptr;
        }
        tex->setReleaseCallback(std::move(cb));
        return tex;
    }
private:
    sk_sp<RefCntedCallback> fRel;
    GraphitePromiseTextureFulfillProc fFulfill;
    GraphitePromiseTextureFulfillContext fCtx;
    GraphitePromiseTextureReleaseProc fTexRel;
    std::string fLabel;
};

}  // namespace

TextureProxyView MakeBitmapProxyView(Recorder* recorder, const SkBitmap& bitmap,
                                     sk_sp<SkMipmap> mipmapsIn, Mipmapped mipmapped,
                                     Budgeted budgeted, std::string_view label) {
    const Caps* caps = recorder->priv().caps();
    const SkColorType ct = bitmap.info().colorType();
    if (bitmap.dimensions().area() <= 1) mipmapped = Mipmapped::kNo;
    auto ti = caps->getDefaultSampledTextureInfo(ct, mipmapped, recorder->priv().isProtected(),
                                                 Renderable::kNo);
    if (!ti.isValid() || !SkImageInfoIsValid(bitmap.info())) return {};

    int nLevels = (mipmapped == Mipmapped::kYes)
            ? SkMipmap::ComputeLevelCount(bitmap.width(), bitmap.height()) + 1 : 1;
    sk_sp<SkMipmap> mips = std::move(mipmapsIn);
    skia_private::STArray<16, MipLevel> levels(nLevels);
    levels.push_back({bitmap.getPixels(), bitmap.rowBytes()});
    if (nLevels > 1) {
        if (!mips && !(mips = sk_sp<SkMipmap>(SkMipmap::Build(bitmap.pixmap(), nullptr)))) {
            SKIA_LOG_E("Generating mipmaps failed");
            return {};
        }
        for (int i = 1; i < nLevels; ++i) {
            SkMipmap::Level lvl;
            SkAssertResult(mips->getLevel(i - 1, &lvl));
            levels.push_back({lvl.fPixmap.addr(), lvl.fPixmap.rowBytes()});
        }
    }

    sk_sp<TextureProxy> proxy = TextureProxy::Make(
            caps, recorder->priv().resourceProvider(), bitmap.dimensions(), ti, budgeted, label);
    if (!proxy) return {};
    Swizzle swiz = ReadSwizzleForColorType(ct, proxy->format());
    const SkColorInfo& ci = bitmap.info().colorInfo();
    UploadSource src = UploadSource::Make(
            caps, {std::move(proxy), swiz}, ci, ci, levels, SkIRect::MakeSize(bitmap.dimensions()));
    if (!src.isValid()) {
        SKIA_LOG_E("MakeBitmapProxyView: Could not create UploadSource");
        return {};
    }
    if (src.attemptUploadOnhost()) return src.view();
    if (!recorder->priv().rootUploadList()->recordUpload(
                recorder, src, std::make_unique<ImageUploadContext>())) {
        SKIA_LOG_E("MakeBitmapProxyView: Could not create UploadInstance");
        return {};
    }
    return src.view();
}

sk_sp<TextureProxy> MakePromiseImageLazyProxy(
        const Caps* caps, SkISize dims, TextureInfo ti, Volatile isVolatile,
        sk_sp<RefCntedCallback> rel, GraphitePromiseTextureFulfillProc fulfill,
        GraphitePromiseTextureFulfillContext ctx, GraphitePromiseTextureReleaseProc texRel,
        std::string_view label) {
    if (!fulfill) return nullptr;
    return TextureProxy::MakeLazy(
            caps, dims, ti, Budgeted::kNo, isVolatile,
            PromiseLazyInstantiateCallback{std::move(rel), fulfill, ctx, texRel, label});
}

size_t ComputeSize(SkISize dims, const TextureInfo& info) {
    return skia_rs_graphite_device_compute_texture_size(
            to_rs_isize(dims), static_cast<uint8_t>(TextureInfoPriv::ViewFormat(info)),
            static_cast<uint8_t>(info.sampleCount()), info.mipmapped() == Mipmapped::kYes);
}

sk_sp<Image> CopyAsDraw(Recorder* recorder, DrawContext* dc, const SkImage* image,
                        const SkIRect& subset, const SkColorInfo& dstCI, Budgeted budgeted,
                        Mipmapped mipmapped, SkBackingFit fit, std::string_view label) {
    SkImageInfo dstInfo = SkImageInfo::Make(
            subset.size(), make_renderable(image->imageInfo().colorInfo(), dstCI));
    sk_sp<Surface> surf = Surface::MakeScratch(
            recorder, dstInfo, label, budgeted, mipmapped, fit, /*allowUnpremul=*/true);
    if (!surf) return nullptr;
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);
    surf->getCanvas()->drawImage(image, -subset.left(), -subset.top(), SkFilterMode::kNearest, &paint);
    surf->flushToDrawContext(dc);
    return surf->asImage(dstCI.colorType(), final_alphatype(image->alphaType(), dstInfo.alphaType()));
}

sk_sp<Image> RescaleImage(Recorder* recorder, const Image_Base* srcImage, SkIRect srcIRect,
                          const SkImageInfo& dstInfo, SkImage::RescaleGamma rescaleGamma,
                          SkImage::RescaleMode rescaleMode) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkColorInfo stepInfo = make_renderable(srcImage->imageInfo().colorInfo(),
                                           srcImage->imageInfo().colorInfo());
    SkColorInfo renderDstCI = make_renderable(srcImage->imageInfo().colorInfo(), dstInfo.colorInfo());
    sk_sp<Surface> dst = Surface::MakeScratch(
            recorder, SkImageInfo::Make(dstInfo.dimensions(), renderDstCI),
            "RescaleDstTexture", Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kExact, true);
    if (!dst) return nullptr;

    SkRect srcRect = SkRect::Make(srcIRect), dstRect = SkRect::Make(dstInfo.dimensions());
    SkISize finalSize = dstInfo.dimensions();
    if (finalSize == srcIRect.size()) {
        rescaleGamma = Image::RescaleGamma::kSrc;
        rescaleMode = Image::RescaleMode::kNearest;
    }

    sk_sp<Image_Base> tempInput = sk_ref_sp(srcImage);
    sk_sp<Surface> tempOutput;
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);

    if (rescaleGamma == Image::RescaleGamma::kLinear && stepInfo.colorSpace() &&
        !stepInfo.colorSpace()->gammaIsLinear()) {
        SkImageInfo gammaInfo = SkImageInfo::Make(
                srcIRect.size(), stepInfo.makeColorSpace(stepInfo.colorSpace()->makeLinearGamma()));
        tempOutput = Surface::MakeScratch(recorder, gammaInfo, "RescaleLinearGammaTexture");
        if (!tempOutput) return nullptr;
        SkRect gr = SkRect::Make(srcIRect.size());
        tempOutput->getCanvas()->drawImageRect(
                tempInput, srcRect, gr, SkSamplingOptions(SkFilterMode::kNearest), &paint,
                SkCanvas::kStrict_SrcRectConstraint);
        tempInput = tempOutput->asImage();
        srcRect = gr;
        stepInfo = gammaInfo.colorInfo();
    }

    SkSamplingOptions sampling =
            rescaleMode == Image::RescaleMode::kRepeatedCubic
                    ? SkSamplingOptions(SkCubicResampler::CatmullRom())
                    : SkSamplingOptions(rescaleMode == Image::RescaleMode::kNearest
                                                ? SkFilterMode::kNearest : SkFilterMode::kLinear);
    do {
        FfiISize nrs = skia_rs_graphite_device_compute_next_rescale_step(
                srcRect.width(), srcRect.height(), to_rs_isize(finalSize),
                static_cast<int32_t>(rescaleMode));
        SkISize nextDims = {nrs.width, nrs.height};
        SkRect stepDstRect;
        if (nextDims == finalSize) {
            tempOutput = dst;
            stepDstRect = dstRect;
        } else {
            tempOutput = Surface::MakeScratch(
                    recorder, SkImageInfo::Make(nextDims, stepInfo), "RescaleImageTempTexture");
            if (!tempOutput) return nullptr;
            stepDstRect = SkRect::Make(tempOutput->imageInfo().dimensions());
        }
        tempOutput->getCanvas()->drawImageRect(
                tempInput, srcRect, stepDstRect, sampling, &paint,
                SkCanvas::kStrict_SrcRectConstraint);
        tempInput = tempOutput->asImage();
        srcRect = SkRect::Make(nextDims);
    } while (srcRect.width() != finalSize.width() || srcRect.height() != finalSize.height());

    return dst->asImage(dstInfo.colorType(),
                        final_alphatype(srcImage->alphaType(), renderDstCI.alphaType()));
}

bool GenerateMipmaps(Recorder* recorder, DrawContext* dc, sk_sp<TextureProxy> texture) {
    SkASSERT(texture->mipmapped() == Mipmapped::kYes);
    auto [ct, _] = TextureFormatColorTypeInfo(texture->format());
    SkColorInfo ci{ct, kOpaque_SkAlphaType, nullptr};
    sk_sp<SkImage> scratchImg(new Image({texture, ReadSwizzleForColorType(ct, texture->format())}, ci));
    SkISize base = texture->dimensions();
    sk_sp<Surface> scratch[2];
    for (int i = 0; i < 2; ++i) {
        SK_UNSAFE_TODO(scratch[i]) = Surface::MakeScratch(
                recorder, SkImageInfo::Make({std::max(1, base.width() >> (i + 1)),
                                             std::max(1, base.height() >> (i + 1))}, ci),
                "GenerateMipmapsScratchTexture", Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kApprox);
        if (SK_UNSAFE_TODO(!scratch[i])) return false;
    }

    FfiMipmapStep buf[32];
    size_t n = skia_rs_graphite_device_compute_mipmap_level_sizes(to_rs_isize(base), buf, std::size(buf));
    std::vector<FfiMipmapStep> ov;
    const FfiMipmapStep* steps = buf;
    if (n > std::size(buf)) {
        ov.resize(n);
        skia_rs_graphite_device_compute_mipmap_level_sizes(to_rs_isize(base), ov.data(), ov.size());
        steps = ov.data();
    }
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);
    for (size_t i = 0; i < n; ++i) {
        const int lvl = steps[i].mip_level;
        SkISize srcSz{steps[i].src_size.width, steps[i].src_size.height};
        SkISize dstSz{steps[i].dst_size.width, steps[i].dst_size.height};
        Surface* s = scratch[(lvl - 1) & 1].get();
        s->getCanvas()->drawImageRect(scratchImg, SkRect::Make(srcSz), SkRect::Make(dstSz),
                                      SkFilterMode::kLinear, &paint, SkCanvas::kStrict_SrcRectConstraint);
        s->flushToDrawContext(dc);
        auto copy = CopyTextureToTextureTask::Make(
                s->target().refProxy(), SkIRect::MakeSize(dstSz), texture, {0, 0}, lvl);
        if (!copy) return false;
        if (dc) dc->recordDependency(std::move(copy));
        else    recorder->priv().add(std::move(copy));
        scratchImg = s->asImage();
    }
    return true;
}

std::pair<sk_sp<SkImage>, SkSamplingOptions> GetGraphiteBacked(Recorder* recorder,
                                                               const SkImage* imageIn,
                                                               SkSamplingOptions sampling) {
    bool reqMip = sampling.mipmap != SkMipmapMode::kNone;
    const bool isG = as_IB(imageIn)->isGraphiteBacked();
    sk_sp<SkImage> result;
    bool isTexturable = true;
    if (isG) {
        result = sk_ref_sp(imageIn);
        for (const TextureProxyView& v : static_cast<const Image_Base*>(result.get())->textureProxyViews()) {
            if (v && !recorder->priv().caps()->isTexturable(v.proxy()->textureInfo())) {
                isTexturable = false;
                break;
            }
        }
    } else {
        auto pre = skia_rs_graphite_device_resolve_graphite_backed_sampling(
                imageIn->dimensions().area(), reqMip, false, true, false, false);
        result = recorder->clientImageProvider()->findOrCreate(recorder, imageIn, {pre.mipmapped});
        if (!valid_client_provided_image(result.get(), imageIn)) result = nullptr;
    }

    auto res = skia_rs_graphite_device_resolve_graphite_backed_sampling(
            imageIn->dimensions().area(), reqMip, isG, isTexturable,
            result ? result->hasMipmaps() : false, sampling.isAniso() && result != nullptr);
    switch (res.sampling_override) {
        case 1: sampling = SkSamplingOptions(SkFilterMode::kNearest); break;
        case 2: sampling = SkSamplingOptions(SkFilterMode::kLinear);  break;
        case 3: sampling = SkSamplingPriv::AnisoFallback(true);       break;
        case 4: sampling = SkSamplingPriv::AnisoFallback(false);      break;
        default: break;
    }
    return {result, sampling};
}

TextureProxyView AsView(const SkImage* img) {
    if (!img || !as_IB(img)->isGraphiteBacked() || as_IB(img)->isYUVA()) return {};
    return reinterpret_cast<const Image*>(img)->textureProxyView();
}

SkColorType ComputeShaderCoverageMaskTargetFormat(const Caps* caps) {
    return static_cast<SkColorType>(skia_rs_graphite_device_compute_shader_coverage_mask_target_format(
            caps->isStorage(caps->getDefaultStorageTextureInfo(kAlpha_8_SkColorType))));
}

}  // namespace skgpu::graphite

// ============================================================================
// SkSurfaces
// ============================================================================

namespace SkSurfaces {

using namespace skgpu::graphite;

sk_sp<SkImage> AsImage(sk_sp<const SkSurface> s) {
    return (s && asConstSB(s.get())->isGraphiteBacked())
            ? static_cast<const Surface*>(s.get())->asImage() : nullptr;
}

sk_sp<SkImage> AsImageCopy(sk_sp<const SkSurface> s, const SkIRect* subset, skgpu::Mipmapped mm) {
    return (s && asConstSB(s.get())->isGraphiteBacked())
            ? static_cast<const Surface*>(s.get())->makeImageCopy(subset, mm) : nullptr;
}

sk_sp<SkSurface> RenderTarget(Recorder* r, const SkImageInfo& info, skgpu::Mipmapped mm,
                              const SkSurfaceProps* props, std::string_view label) {
    if (label.empty()) label = "SkSurfaceRenderTarget";
    auto s = Surface::Make(r, info, label, skgpu::Budgeted::kNo, mm, SkBackingFit::kExact, props);
    if (s && s->target().proxy()) {
        s->target().proxy()->setProvenance(SkPixelStorage::Provenance::ClientRequest());
    }
    return s;
}

sk_sp<SkSurface> WrapBackendTexture(Recorder* r, const BackendTexture& bt, sk_sp<SkColorSpace> cs,
                                    const SkSurfaceProps* props, TextureReleaseProc relP,
                                    ReleaseContext relC, std::string_view label) {
    auto ct = static_cast<SkColorType>(skia_rs_graphite_device_wrap_surface_default_color_type(
            static_cast<uint8_t>(TextureInfoPriv::ViewFormat(bt.info()))));
    return WrapBackendTexture(r, bt, ct, std::move(cs), props, relP, relC, label);
}

sk_sp<SkSurface> WrapBackendTexture(Recorder* r, const BackendTexture& bt, SkColorType ct,
                                    sk_sp<SkColorSpace> cs, const SkSurfaceProps* props,
                                    TextureReleaseProc relP, ReleaseContext relC,
                                    std::string_view label) {
    auto rel = skgpu::RefCntedCallback::Make(relP, relC);
    if (!r) return nullptr;
    SkColorInfo info(ct, kPremul_SkAlphaType, std::move(cs));
    if (!skia_rs_graphite_device_validate_backend_texture(
                bt.isValid(), bt.dimensions().width(), bt.dimensions().height(),
                SkColorInfoIsValid(info), r->priv().caps()->isRenderable(bt.info()),
                static_cast<int32_t>(info.colorType()),
                static_cast<uint8_t>(TextureInfoPriv::ViewFormat(bt.info())))) {
        SKIA_LOG_E("validate_backend_texture failed: backendTex.info = %s; colorType = %d",
                   bt.info().toString().c_str(), info.colorType());
        return nullptr;
    }
    if (label.empty()) label = "SkSurfaceWrappedTexture";
    sk_sp<Texture> tex = r->priv().resourceProvider()->createWrappedTexture(bt, label);
    if (!tex) return nullptr;
    tex->setReleaseCallback(std::move(rel));
    sk_sp<TextureProxy> proxy = TextureProxy::Wrap(std::move(tex));
    proxy->setProvenance(SkPixelStorage::Provenance::ClientRequest());
    SkISize sz = proxy->dimensions();
    sk_sp<Device> dev = Device::Make(
            r, std::move(proxy), sz, info, SkSurfacePropsCopyOrDefault(props), LoadOp::kLoad);
    return dev ? sk_make_sp<Surface>(std::move(dev)) : nullptr;
}

}  // namespace SkSurfaces

// ============================================================================
// SkImages
// ============================================================================

namespace SkImages {

using namespace skgpu::graphite;

namespace {

sk_sp<SkImage> wrap_texture_impl(Recorder* r, const BackendTexture& bt, const SkColorInfo& info,
                                 skgpu::Swizzle swiz, skgpu::Origin origin,
                                 GenerateMipmapsFromBase genMips, sk_sp<skgpu::RefCntedCallback> rel,
                                 std::string_view label) {
    if (!skia_rs_graphite_device_validate_backend_texture(
                bt.isValid(), bt.dimensions().width(), bt.dimensions().height(),
                SkColorInfoIsValid(info), r->priv().caps()->isTexturable(bt.info()),
                static_cast<int32_t>(info.colorType()),
                static_cast<uint8_t>(TextureInfoPriv::ViewFormat(bt.info())))) {
        return nullptr;
    }
    if (label.empty()) label = "WrappedImage";
    sk_sp<Texture> tex = r->priv().resourceProvider()->createWrappedTexture(bt, label);
    if (!tex) { SKIA_LOG_W("Texture creation failed"); return nullptr; }
    tex->setReleaseCallback(std::move(rel));
    TextureProxyView view(TextureProxy::Wrap(std::move(tex)), swiz, origin);
    if (genMips == GenerateMipmapsFromBase::kYes) {
        if (view.proxy()->mipmapped() == skgpu::Mipmapped::kNo ||
            !GenerateMipmaps(r, nullptr, view.refProxy())) {
            SKIA_LOG_W("Failed SkImage::WrapTexture mipmap generation");
            return nullptr;
        }
    }
    return sk_make_sp<Image>(std::move(view), info);
}

sk_sp<SkImage> make_from_bitmap(Recorder* r, const SkColorInfo& ci, const SkBitmap& bmp,
                                sk_sp<SkMipmap> mips, skgpu::Budgeted budgeted,
                                SkImage::RequiredProperties props, std::string_view label) {
    auto view = MakeBitmapProxyView(
            r, bmp, std::move(mips),
            props.fMipmapped ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo, budgeted, label);
    return view ? sk_make_sp<Image>(std::move(view), ci) : nullptr;
}

}  // namespace

sk_sp<SkImage> WrapTexture(Recorder* r, const BackendTexture& bt, SkColorType ct, SkAlphaType at,
                           sk_sp<SkColorSpace> cs, skgpu::Origin origin,
                           GenerateMipmapsFromBase genMips, TextureReleaseProc relP,
                           ReleaseContext relC, std::string_view label) {
    auto rel = skgpu::RefCntedCallback::Make(relP, relC);
    if (!r) return nullptr;
    return wrap_texture_impl(r, bt, {ct, at, std::move(cs)},
                             ReadSwizzleForColorType(ct, TextureInfoPriv::ViewFormat(bt.info())),
                             origin, genMips, std::move(rel), label);
}

sk_sp<SkImage> WrapTexture(Recorder* r, const BackendTexture& bt, SkAlphaType at,
                           sk_sp<SkColorSpace> cs, skgpu::Origin origin,
                           GenerateMipmapsFromBase genMips, TextureReleaseProc relP,
                           ReleaseContext relC, std::string_view label) {
    auto rel = skgpu::RefCntedCallback::Make(relP, relC);
    if (!r) return nullptr;
    auto res = skia_rs_graphite_device_resolve_wrap_texture_format(
            static_cast<uint8_t>(TextureInfoPriv::ViewFormat(bt.info())), static_cast<int32_t>(at));
    return wrap_texture_impl(r, bt,
                             {static_cast<SkColorType>(res.color_type),
                              static_cast<SkAlphaType>(res.alpha_type), std::move(cs)},
                             swizzle_from_key(res.swizzle_key), origin, genMips, std::move(rel), label);
}

sk_sp<SkImage> WrapTexture(Recorder* r, const BackendTexture& bt, SkColorType ct, SkAlphaType at,
                           sk_sp<SkColorSpace> cs, skgpu::Origin origin, TextureReleaseProc relP,
                           ReleaseContext relC, std::string_view label) {
    return WrapTexture(r, bt, ct, at, std::move(cs), origin, GenerateMipmapsFromBase::kNo,
                       relP, relC, label);
}

sk_sp<SkImage> WrapTexture(Recorder* r, const BackendTexture& bt, SkColorType ct, SkAlphaType at,
                           sk_sp<SkColorSpace> cs, TextureReleaseProc relP, ReleaseContext relC,
                           std::string_view label) {
    return WrapTexture(r, bt, ct, at, std::move(cs), skgpu::Origin::kTopLeft,
                       GenerateMipmapsFromBase::kNo, relP, relC, label);
}

sk_sp<SkImage> PromiseTextureFrom(Recorder* r, SkISize dims, const TextureInfo& ti,
                                  const SkColorInfo& ci, skgpu::Origin origin, Volatile isVolatile,
                                  GraphitePromiseTextureFulfillProc fulfill,
                                  GraphitePromiseImageReleaseProc imgRel,
                                  GraphitePromiseTextureReleaseProc texRel,
                                  GraphitePromiseImageContext imgCtx, std::string_view label) {
    imgRel = imgRel ? imgRel : [](void*) {};
    auto rel = skgpu::RefCntedCallback::Make(imgRel, imgCtx);
    if (!r || !SkImageInfoIsValid(SkImageInfo::Make(dims, ci))) return nullptr;
    TextureFormat fmt = TextureInfoPriv::ViewFormat(ti);
    if (!AreColorTypeAndFormatCompatible(ci.colorType(), fmt)) return nullptr;
    auto proxy = MakePromiseImageLazyProxy(r->priv().caps(), dims, ti, isVolatile, std::move(rel),
                                           fulfill, imgCtx, texRel, label);
    if (!proxy) return nullptr;
    return sk_make_sp<Image>(TextureProxyView(std::move(proxy),
                                              ReadSwizzleForColorType(ci.colorType(), fmt), origin),
                             ci);
}

sk_sp<SkImage> PromiseTextureFrom(Recorder* r, SkISize dims, const TextureInfo& ti,
                                  const SkColorInfo& ci, Volatile isVolatile,
                                  GraphitePromiseTextureFulfillProc fulfill,
                                  GraphitePromiseImageReleaseProc imgRel,
                                  GraphitePromiseTextureReleaseProc texRel,
                                  GraphitePromiseImageContext imgCtx) {
    return PromiseTextureFrom(r, dims, ti, ci, skgpu::Origin::kTopLeft, isVolatile,
                              fulfill, imgRel, texRel, imgCtx);
}

sk_sp<SkImage> PromiseTextureFromYUVA(Recorder* r, const YUVABackendTextureInfo& bti,
                                      sk_sp<SkColorSpace> cs, Volatile isVolatile,
                                      GraphitePromiseTextureFulfillProc fulfill,
                                      GraphitePromiseImageReleaseProc imgRel,
                                      GraphitePromiseTextureReleaseProc texRel,
                                      GraphitePromiseImageContext imgCtx,
                                      GraphitePromiseTextureFulfillContext planeCtxs[],
                                      std::string_view label) {
    auto rel = skgpu::RefCntedCallback::Make(imgRel, imgCtx);
    if (!r) return nullptr;
    SkISize dims[SkYUVAInfo::kMaxPlanes];
    if (!bti.yuvaInfo().planeDimensions(dims)) return nullptr;
    std::string lbl = rust_chained_label(label, "Wrapped_PromiseYUVPlane", "_PromiseYUVPlane");
    TextureProxyView planes[SkYUVAInfo::kMaxPlanes];
    for (int i = 0; i < bti.numPlanes(); ++i) {
        SK_UNSAFE_TODO(planes[i]) = TextureProxyView(MakePromiseImageLazyProxy(
                r->priv().caps(), SK_UNSAFE_TODO(dims[i]), bti.planeTextureInfo(i), isVolatile,
                rel, fulfill, SK_UNSAFE_TODO(planeCtxs[i]), texRel, lbl));
    }
    return Image_YUVA::Make(r->priv().caps(), bti.yuvaInfo(), SkSpan(planes), std::move(cs));
}

sk_sp<SkImage> SubsetTextureFrom(Recorder* r, const SkImage* img, const SkIRect& subset,
                                 SkImage::RequiredProperties props) {
    return (r && img) ? TextureFromImage(r, img->makeSubset(r, subset, props), props) : nullptr;
}

sk_sp<SkImage> MakeWithFilter(Recorder* r, sk_sp<SkImage> src, const SkImageFilter* filter,
                              const SkIRect& subset, const SkIRect& clipBounds,
                              SkIRect* outSubset, SkIPoint* offset) {
    if (!r || !src || !filter) return nullptr;
    auto backend = skif::MakeGraphiteBackend(r, {}, src->colorType());
    auto img = as_IFB(filter)->makeImageWithFilter(
            std::move(backend), std::move(src), subset, clipBounds, outSubset, offset);
    return img ? static_cast<Image_Base*>(img.get())->makeNonBudgeted(r) : nullptr;
}

sk_sp<SkImage> TextureFromImage(Recorder* r, const SkImage* img, SkImage::RequiredProperties props) {
    if (!r || !img) return nullptr;
    if (img->dimensions().area() <= 1) props.fMipmapped = false;
    auto* ib = as_IB(img);
    SkASSERT(!ib->isGaneshBacked());
    if (ib->isRasterBacked()) {
        auto* ras = static_cast<const SkImage_Raster*>(ib);
        return make_from_bitmap(r, ras->imageInfo().colorInfo(), ras->bitmap(), ras->refMips(),
                                skgpu::Budgeted::kNo, props, "RasterBitmapTexture");
    }
    if (ib->isLazyGenerated()) {
        auto* lazy = static_cast<const SkImage_Lazy*>(ib);
        if (lazy->type() == SkImage_Base::Type::kLazyPicture) {
            auto* pic = static_cast<const SkImage_Picture*>(lazy);
            auto surf = Surface::Make(
                    r, lazy->imageInfo(), "LazySkImagePictureTexture", skgpu::Budgeted::kNo,
                    props.fMipmapped ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo,
                    SkBackingFit::kExact, pic->props());
            if (!surf) { SKIA_LOG_E("Failed to create Surface"); return nullptr; }
            pic->replay(surf->getCanvas());
            return surf->asImage();
        }
        SkBitmap bmp;
        if (lazy->getROPixels(nullptr, &bmp, SkImage_Lazy::CachingHint::kDisallow_CachingHint)) {
            return make_from_bitmap(r, lazy->imageInfo().colorInfo(), bmp, nullptr,
                                    skgpu::Budgeted::kNo, props, "LazySkImageBitmapTexture");
        }
        return nullptr;
    }
    SkASSERT(ib->isGraphiteBacked());
    return ib->makeSubset(r, ib->bounds(), props);
}

sk_sp<SkImage> TextureFromYUVAPixmaps(Recorder* r, const SkYUVAPixmaps& pixmaps,
                                      SkImage::RequiredProperties props, bool limitToMaxTexSize,
                                      sk_sp<SkColorSpace> cs, std::string_view label) {
    if (!r) return nullptr;
    auto sr = skia_rs_graphite_device_compute_yuva_scale_dimensions(
            pixmaps.yuvaInfo().width(), pixmaps.yuvaInfo().height(),
            r->priv().caps()->maxTextureSize(), limitToMaxTexSize);
    if (sr.status == 2) return nullptr;
    const bool resized = (sr.status == 1);
    SkYUVAPixmapInfo info = resized
            ? SkYUVAPixmapInfo(pixmaps.yuvaInfo().makeDimensions({sr.new_dims.width, sr.new_dims.height}),
                               pixmaps.dataType(), nullptr)
            : pixmaps.pixmapsInfo();
    std::string lbl = rust_chained_label(label, "YUVRasterBitmapPlane", "_YUVBitmapPlane");
    auto mm = props.fMipmapped ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;
    TextureProxyView planes[SkYUVAInfo::kMaxPlanes];
    for (int i = 0; i < info.yuvaInfo().numPlanes(); ++i) {
        SkBitmap bmp;
        bool ok = resized ? (bmp.tryAllocPixels(info.planeInfo(i)) &&
                             pixmaps.plane(i).scalePixels(bmp.pixmap(), SkFilterMode::kLinear))
                          : bmp.installPixels(pixmaps.plane(i));
        if (!ok) return nullptr;
        SK_UNSAFE_TODO(planes[i]) = MakeBitmapProxyView(r, bmp, nullptr, mm, skgpu::Budgeted::kNo, lbl);
    }
    return Image_YUVA::Make(r->priv().caps(), info.yuvaInfo(), SkSpan(planes), std::move(cs));
}

sk_sp<SkImage> TextureFromYUVATextures(Recorder* r, const YUVABackendTextures& yuvaTex,
                                       sk_sp<SkColorSpace> cs, TextureReleaseProc relP,
                                       ReleaseContext relC, std::string_view label) {
    auto rel = skgpu::RefCntedCallback::Make(relP, relC);
    if (!r) return nullptr;
    std::string lbl = rust_chained_label(label, "Wrapped_YUVPlane", "_YUVPlane");
    TextureProxyView planes[SkYUVAInfo::kMaxPlanes];
    for (int i = 0; i < yuvaTex.yuvaInfo().numPlanes(); ++i) {
        auto tex = r->priv().resourceProvider()->createWrappedTexture(yuvaTex.planeTexture(i), lbl);
        if (!tex) { SKIA_LOG_W("Failed to wrap backend texture for YUVA plane %d", i); return nullptr; }
        tex->setReleaseCallback(rel);
        SK_UNSAFE_TODO(planes[i]) = TextureProxyView(TextureProxy::Wrap(std::move(tex)));
    }
    return Image_YUVA::Make(r->priv().caps(), yuvaTex.yuvaInfo(), SkSpan(planes), std::move(cs));
}

sk_sp<SkImage> TextureFromYUVAImages(Recorder* r, const SkYUVAInfo& info,
                                     SkSpan<const sk_sp<SkImage>> imgs, sk_sp<SkColorSpace> cs) {
    return Image_YUVA::WrapImages(r->priv().caps(), info, imgs, std::move(cs));
}

}  // namespace SkImages

// ============================================================================
// SkSpecialImages & skif::MakeGraphiteBackend
// ============================================================================

namespace SkSpecialImages {

sk_sp<SkSpecialImage> MakeGraphite(skgpu::graphite::Recorder* r, const SkIRect& subset,
                                   sk_sp<SkImage> img, const SkSurfaceProps& props) {
    if (!img || subset.isEmpty()) return nullptr;
    SkASSERT(img->bounds().contains(subset));
    if (!as_IB(img)->isGraphiteBacked()) {
        if (!r) return nullptr;
        auto [gImg, _] = skgpu::graphite::GetGraphiteBacked(r, img.get(), {});
        if (!gImg) return nullptr;
        img = std::move(gImg);
    }
    return sk_make_sp<skgpu::graphite::SpecialImage>(subset, std::move(img), props);
}

}  // namespace SkSpecialImages

namespace skif {

namespace {
class GraphiteBackend : public Backend, private SkShaderBlurAlgorithm, private SkBlurEngine {
public:
    GraphiteBackend(skgpu::graphite::Recorder* r, const SkSurfaceProps& p, SkColorType ct)
            : Backend(SkImageFilterCache::Create(SkImageFilterCache::kDefaultTransientSize), p, ct)
            , fRecorder(r) {}
    sk_sp<SkDevice> makeDevice(SkISize sz, sk_sp<SkColorSpace> cs,
                               const SkSurfaceProps* p) const override {
        return skgpu::graphite::Device::Make(
                fRecorder, SkImageInfo::Make(sz, this->colorType(), kPremul_SkAlphaType, std::move(cs)),
                skgpu::Budgeted::kYes, skgpu::Mipmapped::kNo, SkBackingFit::kApprox,
                p ? *p : this->surfaceProps(), skgpu::graphite::LoadOp::kDiscard, "ImageFilterResult");
    }
    sk_sp<SkSpecialImage> makeImage(const SkIRect& sub, sk_sp<SkImage> img) const override {
        return SkSpecialImages::MakeGraphite(fRecorder, sub, std::move(img), this->surfaceProps());
    }
    sk_sp<SkImage> getCachedBitmap(const SkBitmap& data) const override {
        auto proxy = skgpu::graphite::RecorderPriv::CreateCachedProxy(
                fRecorder, data, "ImageFilterCachedBitmap");
        if (!proxy) return nullptr;
        const SkColorInfo& ci = data.info().colorInfo();
        auto swiz = skgpu::graphite::ReadSwizzleForColorType(ci.colorType(), proxy->format());
        return sk_make_sp<skgpu::graphite::Image>(
                skgpu::graphite::TextureProxyView(std::move(proxy), swiz), ci);
    }
    const SkBlurEngine* getBlurEngine() const override { return this; }
    const SkBlurEngine::Algorithm* findAlgorithm(SkSize, SkColorType) const override { return this; }
    sk_sp<SkDevice> makeDevice(const SkImageInfo& ii) const override {
        return skgpu::graphite::Device::Make(
                fRecorder, ii, skgpu::Budgeted::kYes, skgpu::Mipmapped::kNo, SkBackingFit::kApprox,
                this->surfaceProps(), skgpu::graphite::LoadOp::kDiscard, "EvalBlurTexture");
    }
private:
    skgpu::graphite::Recorder* fRecorder;
};
}  // namespace

sk_sp<Backend> MakeGraphiteBackend(skgpu::graphite::Recorder* r, const SkSurfaceProps& p,
                                   SkColorType ct) {
    SkASSERT(r);
    return sk_make_sp<GraphiteBackend>(r, p, ct);
}

}  // namespace skif
