/*
 * Safe Rust bridge for Phase 4A.13 (`skia-rs-ganesh-surface`):
 *   - src/gpu/ganesh/surface/SkSurface_Ganesh.cpp
 */

#include "src/gpu/ganesh/surface/SkSurface_Ganesh.h"

#include "include/core/SkCanvas.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImage.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkSurface.h"
#include "include/core/SkSurfaceProps.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextThreadSafeProxy.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/SkSurfaceGanesh.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/GrDeferredDisplayList.h"
#include "include/private/chromium/GrSurfaceCharacterization.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkDevice.h"
#include "src/core/SkSurfacePriv.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/SkRenderEngineAbortf.h"
#include "src/gpu/ganesh/Device.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrContextThreadSafeProxyPriv.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrGpuResourcePriv.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/image/SkImage_Ganesh.h"
#include "src/image/SkImage_Base.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <utility>

class GrBackendSemaphore;
class SkCapabilities;
class SkPaint;
class SkPixmap;

namespace {

struct FfiCharCompatInput {
    bool has_direct_context;
    bool characterization_valid;
    bool vk_secondary_cb_compatible;
    bool surface_color_type_unknown;
    bool char_is_textureable;
    bool target_is_textureable;
    bool char_is_mipmapped;
    bool target_is_mipmapped;
    bool char_uses_gl_fbo0;
    bool target_uses_gl_fbo0;
    bool context_matches;
    bool origin_matches;
    bool format_matches;
    bool width_matches;
    bool height_matches;
    bool color_type_matches;
    bool color_space_matches;
    bool is_protected_matches;
    bool surface_props_matches;
    int32_t char_sample_count;
    int32_t target_sample_count;
    size_t char_cache_max_bytes;
    size_t target_cache_max_bytes;
};

extern "C" {
bool skia_rs_ganesh_surface_ext_access_notifies_change(uint8_t access);
uint8_t skia_rs_ganesh_surface_plan_snapshot(bool has_subset,
                                             bool has_texture_proxy,
                                             bool refs_wrapped_objects);
uint8_t skia_rs_ganesh_surface_plan_copy_on_write(bool surface_must_cow, bool is_discard_mode);
bool skia_rs_ganesh_surface_is_char_compatible(const FfiCharCompatInput* inp);
uint8_t skia_rs_ganesh_surface_validate_backend_tex_for_surf(bool tex_valid,
                                                             bool format_valid,
                                                             bool ct_and_format_compatible,
                                                             bool format_renderable,
                                                             bool require_texturable,
                                                             bool format_texturable);
bool skia_rs_ganesh_surface_validate_backend_rt_for_surf(bool ct_and_format_compatible,
                                                         bool format_renderable,
                                                         int32_t stencil_bits);
bool skia_rs_ganesh_surface_can_create_from_char(bool has_context,
                                                 bool char_valid,
                                                 bool uses_gl_fbo0,
                                                 bool vk_secondary_cb_compatible);
void skia_rs_ganesh_surface_normalize_rt_params(int32_t sample_count,
                                                bool should_create_with_mips,
                                                bool caps_mipmap_support,
                                                int32_t* out_sample_count,
                                                bool* out_mipmapped);
}

inline uint8_t access_to_u8(SkSurfaces::BackendHandleAccess access) {
    switch (access) {
        case SkSurfaces::BackendHandleAccess::kFlushRead:    return 0;
        case SkSurfaces::BackendHandleAccess::kFlushWrite:   return 1;
        case SkSurfaces::BackendHandleAccess::kDiscardWrite: return 2;
    }
    return 0;
}

}  // anonymous namespace

SkSurface_Ganesh::SkSurface_Ganesh(sk_sp<skgpu::ganesh::Device> device)
        : INHERITED(device->width(), device->height(), &device->surfaceProps(), nullptr)
        , fDevice(std::move(device)) {
    SkASSERT(fDevice->targetProxy()->priv().isExact());
}

SkSurface_Ganesh::~SkSurface_Ganesh() {
    if (this->hasCachedImage()) {
        as_IB(this->refCachedImage())->generatingSurfaceIsDeleted();
    }
}

GrRecordingContext* SkSurface_Ganesh::onGetRecordingContext() const {
    return fDevice->recordingContext();
}

skgpu::ganesh::Device* SkSurface_Ganesh::getDevice() { return fDevice.get(); }

SkImageInfo SkSurface_Ganesh::imageInfo() const { return fDevice->imageInfo(); }

static GrRenderTarget* prepare_rt_for_external_access(SkSurface_Ganesh* surface,
                                                      SkSurfaces::BackendHandleAccess access) {
    auto dContext = surface->recordingContext()->asDirectContext();
    if (!dContext || dContext->abandoned()) {
        return nullptr;
    }

    if (skia_rs_ganesh_surface_ext_access_notifies_change(access_to_u8(access))) {
        surface->notifyContentWillChange(SkSurface::kRetain_ContentChangeMode);
    }

    GrDirectContext::FlushResult result =
            dContext->priv().flushSurface(surface->getDevice()->targetProxy());
    if (!result.fSuccess) {
        return nullptr;
    }
    return surface->getDevice()->targetProxy()->peekRenderTarget();
}

GrBackendTexture SkSurface_Ganesh::getBackendTexture(BackendHandleAccess access) {
    GrRenderTarget* rt = prepare_rt_for_external_access(this, access);
    if (!rt) {
        return GrBackendTexture();
    }
    GrTexture* texture = rt->asTexture();
    if (texture) {
        return texture->getBackendTexture();
    }
    return GrBackendTexture();
}

GrBackendRenderTarget SkSurface_Ganesh::getBackendRenderTarget(BackendHandleAccess access) {
    GrRenderTarget* rt = prepare_rt_for_external_access(this, access);
    if (!rt) {
        return GrBackendRenderTarget();
    }
    return rt->getBackendRenderTarget();
}

SkCanvas* SkSurface_Ganesh::onNewCanvas() { return new SkCanvas(fDevice); }

sk_sp<SkSurface> SkSurface_Ganesh::onNewSurface(const SkImageInfo& info) {
    GrSurfaceProxyView targetView = fDevice->readSurfaceView();
    int sampleCount = targetView.asRenderTargetProxy()->numSamples();
    GrSurfaceOrigin origin = targetView.origin();
    static const skgpu::Budgeted kBudgeted = skgpu::Budgeted::kNo;
    bool isProtected = targetView.asRenderTargetProxy()->isProtected() == GrProtected::kYes;
    return SkSurfaces::RenderTarget(fDevice->recordingContext(), kBudgeted, info, sampleCount,
                                    origin, &this->props(), false, isProtected);
}

sk_sp<SkImage> SkSurface_Ganesh::onNewImageSnapshot(const SkIRect* subset) {
    GrRenderTargetProxy* rtp = fDevice->targetProxy();
    if (!rtp) {
        return nullptr;
    }
    auto rContext = fDevice->recordingContext();
    GrSurfaceProxyView srcView = fDevice->readSurfaceView();
    skgpu::Budgeted budgeted = rtp->isBudgeted();

    uint8_t strat = skia_rs_ganesh_surface_plan_snapshot(
            subset != nullptr, srcView.asTextureProxy() != nullptr, rtp->refsWrappedObjects());
    if (strat == 1) {
        return SkImage_Ganesh::MakeWithVolatileSrc(
                sk_ref_sp(rContext), srcView, fDevice->imageInfo().colorInfo());
    } else if (strat == 2) {
        auto rect = subset ? *subset : SkIRect::MakeSize(srcView.dimensions());
        skgpu::Mipmapped mipmapped = srcView.mipmapped();
        srcView = GrSurfaceProxyView::Copy(rContext, std::move(srcView), mipmapped, rect,
                                           SkBackingFit::kExact, budgeted,
                                           "SurfaceGpu_NewImageSnapshot");
    }

    const SkImageInfo info = fDevice->imageInfo();
    if (!srcView.asTextureProxy()) {
        return nullptr;
    }
    SkASSERT(srcView.proxy()->priv().isExact());
    return sk_make_sp<SkImage_Ganesh>(
            sk_ref_sp(rContext), kNeedNewImageUniqueID, std::move(srcView), info.colorInfo());
}

void SkSurface_Ganesh::onWritePixels(const SkPixmap& src, int x, int y) {
    fDevice->writePixels(src, x, y);
}

void SkSurface_Ganesh::onAsyncRescaleAndReadPixels(const SkImageInfo& info,
                                                   SkIRect srcRect,
                                                   RescaleGamma rescaleGamma,
                                                   RescaleMode rescaleMode,
                                                   ReadPixelsCallback callback,
                                                   ReadPixelsContext context) {
    fDevice->asyncRescaleAndReadPixels(info, srcRect, rescaleGamma, rescaleMode, callback, context);
}

void SkSurface_Ganesh::onAsyncRescaleAndReadPixelsYUV420(SkYUVColorSpace yuvColorSpace,
                                                         bool readAlpha,
                                                         sk_sp<SkColorSpace> dstColorSpace,
                                                         SkIRect srcRect,
                                                         SkISize dstSize,
                                                         RescaleGamma rescaleGamma,
                                                         RescaleMode rescaleMode,
                                                         ReadPixelsCallback callback,
                                                         ReadPixelsContext context) {
    fDevice->asyncRescaleAndReadPixelsYUV420(yuvColorSpace, readAlpha, std::move(dstColorSpace),
                                             srcRect, dstSize, rescaleGamma, rescaleMode, callback,
                                             context);
}

bool SkSurface_Ganesh::onCopyOnWrite(ContentChangeMode mode) {
    GrSurfaceProxyView readSurfaceView = fDevice->readSurfaceView();
    sk_sp<SkImage> image = this->refCachedImage();
    SkASSERT(image);

    bool mustCoW = static_cast<SkImage_Ganesh*>(image.get())
                           ->surfaceMustCopyOnWrite(readSurfaceView.proxy());
    uint8_t act =
            skia_rs_ganesh_surface_plan_copy_on_write(mustCoW, kDiscard_ContentChangeMode == mode);
    if (act == 1) {
        if (!fDevice->replaceBackingProxy(mode)) {
            return false;
        }
    } else if (act == 2) {
        this->SkSurface_Ganesh::onDiscard();
    }
    return true;
}

void SkSurface_Ganesh::onDiscard() { fDevice->discard(); }

void SkSurface_Ganesh::resolveMSAA() { fDevice->resolveMSAA(); }

bool SkSurface_Ganesh::onWait(int numSemaphores,
                              const GrBackendSemaphore* waitSemaphores,
                              bool deleteSemaphoresAfterWait) {
    return fDevice->wait(numSemaphores, waitSemaphores, deleteSemaphoresAfterWait);
}

bool SkSurface_Ganesh::onCharacterize(GrSurfaceCharacterization* characterization) const {
    auto direct = fDevice->recordingContext()->asDirectContext();
    if (!direct) {
        return false;
    }

    SkImageInfo ii = fDevice->imageInfo();
    if (ii.colorType() == kUnknown_SkColorType) {
        return false;
    }

    GrSurfaceProxyView readSurfaceView = fDevice->readSurfaceView();
    size_t maxResourceBytes = direct->getResourceCacheLimit();
    skgpu::Mipmapped mipmapped = readSurfaceView.asTextureProxy()
                                         ? readSurfaceView.asTextureProxy()->mipmapped()
                                         : skgpu::Mipmapped::kNo;
    bool usesGLFBO0 = readSurfaceView.asRenderTargetProxy()->glRTFBOIDIs0();
    SkASSERT(!usesGLFBO0 || !SkToBool(readSurfaceView.asTextureProxy()));
    bool vkRTSupportsInputAttachment =
            readSurfaceView.asRenderTargetProxy()->supportsVkInputAttachment();
    GrBackendFormat format = readSurfaceView.proxy()->backendFormat();
    int numSamples = readSurfaceView.asRenderTargetProxy()->numSamples();
    GrProtected isProtected = readSurfaceView.asRenderTargetProxy()->isProtected();

    characterization->set(
            direct->threadSafeProxy(),
            maxResourceBytes,
            ii,
            format,
            readSurfaceView.origin(),
            numSamples,
            GrSurfaceCharacterization::Textureable(SkToBool(readSurfaceView.asTextureProxy())),
            mipmapped,
            GrSurfaceCharacterization::UsesGLFBO0(usesGLFBO0),
            GrSurfaceCharacterization::VkRTSupportsInputAttachment(vkRTSupportsInputAttachment),
            GrSurfaceCharacterization::VulkanSecondaryCBCompatible(false),
            isProtected,
            this->props());
    return true;
}

void SkSurface_Ganesh::onDraw(SkCanvas* canvas,
                              SkScalar x,
                              SkScalar y,
                              const SkSamplingOptions& sampling,
                              const SkPaint* paint) {
    auto tryDraw = [&] {
        auto surfaceContext = fDevice->recordingContext();
        auto canvasContext = GrAsDirectContext(canvas->recordingContext());
        if (!canvasContext) {
            return false;
        }
        if (canvasContext->priv().contextID() != surfaceContext->priv().contextID()) {
            return false;
        }
        GrSurfaceProxyView srcView = fDevice->readSurfaceView();
        if (!srcView.asTextureProxyRef()) {
            return false;
        }
        const SkImageInfo info = fDevice->imageInfo();
        sk_sp<SkImage> image = sk_make_sp<SkImage_Ganesh>(
                sk_ref_sp(canvasContext), kNeedNewImageUniqueID, std::move(srcView),
                info.colorInfo());
        canvas->drawImage(image.get(), x, y, sampling, paint);
        return true;
    };
    if (!tryDraw()) {
        INHERITED::onDraw(canvas, x, y, sampling, paint);
    }
}

bool SkSurface_Ganesh::onIsCompatible(const GrSurfaceCharacterization& characterization) const {
    auto direct = fDevice->recordingContext()->asDirectContext();
    if (!direct || !characterization.isValid()) {
        return false;
    }

    SkImageInfo ii = fDevice->imageInfo();
    GrSurfaceProxyView targetView = fDevice->readSurfaceView();
    auto* texProxy = targetView.asTextureProxy();
    auto* rtProxy = targetView.asRenderTargetProxy();

    FfiCharCompatInput inp{};
    inp.has_direct_context = true;
    inp.characterization_valid = true;
    inp.vk_secondary_cb_compatible = characterization.vulkanSecondaryCBCompatible();
    inp.surface_color_type_unknown = (ii.colorType() == kUnknown_SkColorType);
    inp.char_is_textureable = characterization.isTextureable();
    inp.target_is_textureable = (texProxy != nullptr);
    inp.char_is_mipmapped = characterization.isMipMapped();
    inp.target_is_mipmapped = (texProxy != nullptr && texProxy->mipmapped() == skgpu::Mipmapped::kYes);
    inp.char_uses_gl_fbo0 = characterization.usesGLFBO0();
    inp.target_uses_gl_fbo0 = rtProxy->glRTFBOIDIs0();
    inp.context_matches =
            characterization.contextInfo() && characterization.contextInfo()->priv().matches(direct);
    inp.origin_matches = (characterization.origin() == targetView.origin());
    inp.format_matches = (characterization.backendFormat() == rtProxy->backendFormat());
    inp.width_matches = (characterization.width() == ii.width());
    inp.height_matches = (characterization.height() == ii.height());
    inp.color_type_matches = (characterization.colorType() == ii.colorType());
    inp.color_space_matches =
            SkColorSpace::Equals(characterization.colorSpace(), ii.colorInfo().colorSpace());
    inp.is_protected_matches = (characterization.isProtected() == targetView.proxy()->isProtected());
    inp.surface_props_matches = (characterization.surfaceProps() == fDevice->surfaceProps());
    inp.char_sample_count = characterization.sampleCount();
    inp.target_sample_count = rtProxy->numSamples();
    inp.char_cache_max_bytes = characterization.cacheMaxResourceBytes();
    inp.target_cache_max_bytes = direct->getResourceCacheLimit();

    return skia_rs_ganesh_surface_is_char_compatible(&inp);
}

bool SkSurface_Ganesh::draw(sk_sp<const GrDeferredDisplayList> ddl) {
    if (!ddl || !this->isCompatible(ddl->characterization())) {
        return false;
    }
    auto direct = fDevice->recordingContext()->asDirectContext();
    if (!direct || direct->abandoned()) {
        return false;
    }
    GrSurfaceProxyView view = fDevice->readSurfaceView();
    direct->priv().createDDLTask(std::move(ddl), view.asRenderTargetProxyRef());
    return true;
}

sk_sp<const SkCapabilities> SkSurface_Ganesh::onCapabilities() {
    return fDevice->recordingContext()->skCapabilities();
}

static bool validate_backend_texture(const GrCaps* caps,
                                     const GrBackendTexture& tex,
                                     int sampleCnt,
                                     GrColorType grCT,
                                     bool texturable) {
    bool texValid = tex.isValid();
    GrBackendFormat backendFormat = texValid ? tex.getBackendFormat() : GrBackendFormat();
    bool fmtValid = texValid && backendFormat.isValid();
    bool compat = fmtValid && caps->areColorTypeAndFormatCompatible(grCT, backendFormat);
    bool renderable = compat && caps->isFormatAsColorTypeRenderable(grCT, backendFormat, sampleCnt);
    bool isTexturable =
            renderable && (!texturable || caps->isFormatTexturable(backendFormat, tex.textureType()));

    uint8_t rc = skia_rs_ganesh_surface_validate_backend_tex_for_surf(
            texValid, fmtValid, compat, renderable, texturable, isTexturable);
    switch (rc) {
        case 0:
            return true;
        case 1:
            RENDERENGINE_ABORTF("%s failed due to input texture being invalid", __func__);
            return false;
        case 2:
            RENDERENGINE_ABORTF("%s failed due to an invalid format", __func__);
            return false;
        case 3:
            RENDERENGINE_ABORTF("%s failed due to an invalid format and colorType combination",
                                __func__);
            return false;
        case 4:
            RENDERENGINE_ABORTF(
                    "%s failed due to no supported rendering path for the selected "
                    "format and colorType",
                    __func__);
            return false;
        default:
            RENDERENGINE_ABORTF(
                    "%s failed due to no texturing support for the selected format and "
                    "colorType",
                    __func__);
            return false;
    }
}

bool SkSurface_Ganesh::replaceBackendTexture(const GrBackendTexture& backendTexture,
                                             GrSurfaceOrigin origin,
                                             ContentChangeMode mode,
                                             TextureReleaseProc releaseProc,
                                             ReleaseContext releaseContext) {
    auto releaseHelper = skgpu::RefCntedCallback::Make(releaseProc, releaseContext);

    auto rContext = fDevice->recordingContext();
    if (rContext->abandoned() || !backendTexture.isValid()) {
        return false;
    }
    if (backendTexture.width() != this->width() || backendTexture.height() != this->height()) {
        return false;
    }
    auto* oldRTP = fDevice->targetProxy();
    auto oldProxy = sk_ref_sp(oldRTP->asTextureProxy());
    if (!oldProxy) {
        return false;
    }
    auto* oldTexture = oldProxy->peekTexture();
    if (!oldTexture || !oldTexture->resourcePriv().refsWrappedObjects()) {
        return false;
    }
    if (oldTexture->backendFormat() != backendTexture.getBackendFormat()) {
        return false;
    }
    if (oldTexture->getBackendTexture().isSameTexture(backendTexture)) {
        return false;
    }
    SkASSERT(oldTexture->asRenderTarget());
    int sampleCnt = oldTexture->asRenderTarget()->numSamples();
    GrColorType grColorType = SkColorTypeToGrColorType(this->getCanvas()->imageInfo().colorType());
    if (!validate_backend_texture(
                rContext->priv().caps(), backendTexture, sampleCnt, grColorType, true)) {
        return false;
    }

    sk_sp<SkColorSpace> colorSpace = fDevice->imageInfo().refColorSpace();
    SkASSERT(sampleCnt > 0);
    sk_sp<GrTextureProxy> proxy(rContext->priv().proxyProvider()->wrapRenderableBackendTexture(
            backendTexture, sampleCnt, kBorrow_GrWrapOwnership, GrWrapCacheable::kNo,
            std::move(releaseHelper)));
    if (!proxy) {
        return false;
    }

    return fDevice->replaceBackingProxy(mode, sk_ref_sp(proxy->asRenderTargetProxy()), grColorType,
                                        std::move(colorSpace), origin, this->props());
}

// Non-static to preserve exact symbol parity with SkSurface_Ganesh.cpp
bool validate_backend_render_target(const GrCaps* caps,
                                    const GrBackendRenderTarget& rt,
                                    GrColorType grCT) {
    bool compat = caps->areColorTypeAndFormatCompatible(grCT, rt.getBackendFormat());
    bool renderable =
            compat && caps->isFormatAsColorTypeRenderable(grCT, rt.getBackendFormat(), rt.sampleCnt());
    return skia_rs_ganesh_surface_validate_backend_rt_for_surf(compat, renderable, rt.stencilBits());
}

namespace SkSurfaces {

sk_sp<SkSurface> RenderTarget(GrRecordingContext* rContext,
                              const GrSurfaceCharacterization& c,
                              skgpu::Budgeted budgeted) {
    if (!skia_rs_ganesh_surface_can_create_from_char(
                rContext != nullptr, c.isValid(), c.usesGLFBO0(),
                c.vulkanSecondaryCBCompatible())) {
        return nullptr;
    }

    auto device = rContext->priv().createDevice(budgeted, c.imageInfo(), SkBackingFit::kExact,
                                                c.sampleCount(), skgpu::Mipmapped(c.isMipMapped()),
                                                c.isProtected(), c.origin(), c.surfaceProps(),
                                                skgpu::ganesh::Device::InitContents::kClear);
    if (!device) {
        return nullptr;
    }

    sk_sp<SkSurface> result = sk_make_sp<SkSurface_Ganesh>(std::move(device));
#ifdef SK_DEBUG
    if (result) {
        SkASSERT(result->isCompatible(c));
    }
#endif
    return result;
}

sk_sp<SkSurface> RenderTarget(GrRecordingContext* rContext,
                              skgpu::Budgeted budgeted,
                              const SkImageInfo& info,
                              int sampleCount,
                              GrSurfaceOrigin origin,
                              const SkSurfaceProps* props,
                              bool shouldCreateWithMips,
                              bool isProtected) {
    if (!rContext) {
        return nullptr;
    }
    int32_t normSC = 1;
    bool normMM = false;
    skia_rs_ganesh_surface_normalize_rt_params(
            sampleCount, shouldCreateWithMips, rContext->priv().caps()->mipmapSupport(), &normSC,
            &normMM);

    auto device = rContext->priv().createDevice(
            budgeted, info, SkBackingFit::kExact, normSC,
            normMM ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo, GrProtected(isProtected),
            origin, SkSurfacePropsCopyOrDefault(props),
            skgpu::ganesh::Device::InitContents::kClear);
    if (!device) {
        return nullptr;
    }
    return sk_make_sp<SkSurface_Ganesh>(std::move(device));
}

sk_sp<SkSurface> WrapBackendTexture(GrRecordingContext* rContext,
                                    const GrBackendTexture& tex,
                                    GrSurfaceOrigin origin,
                                    int sampleCnt,
                                    SkColorType colorType,
                                    sk_sp<SkColorSpace> colorSpace,
                                    const SkSurfaceProps* props,
                                    TextureReleaseProc textureReleaseProc,
                                    ReleaseContext releaseContext) {
    auto releaseHelper = skgpu::RefCntedCallback::Make(textureReleaseProc, releaseContext);
    if (!rContext) {
        RENDERENGINE_ABORTF("%s failed due to a null context ", __func__);
        return nullptr;
    }
    sampleCnt = std::max(1, sampleCnt);

    GrColorType grColorType = SkColorTypeToGrColorType(colorType);
    if (grColorType == GrColorType::kUnknown) {
        RENDERENGINE_ABORTF("%s failed due to an unsupported colorType %d", __func__, colorType);
        return nullptr;
    }
    if (!validate_backend_texture(rContext->priv().caps(), tex, sampleCnt, grColorType, true)) {
        return nullptr;
    }

    sk_sp<GrTextureProxy> proxy(rContext->priv().proxyProvider()->wrapRenderableBackendTexture(
            tex, sampleCnt, kBorrow_GrWrapOwnership, GrWrapCacheable::kNo,
            std::move(releaseHelper)));
    if (!proxy) {
        RENDERENGINE_ABORTF("%s failed to wrap the texture into a renderable target", __func__);
        return nullptr;
    }

    auto device = rContext->priv().createDevice(grColorType, std::move(proxy), std::move(colorSpace),
                                                origin, SkSurfacePropsCopyOrDefault(props),
                                                skgpu::ganesh::Device::InitContents::kUninit);
    if (!device) {
        RENDERENGINE_ABORTF("%s failed to wrap the renderTarget into a surface", __func__);
        return nullptr;
    }
    return sk_make_sp<SkSurface_Ganesh>(std::move(device));
}

sk_sp<SkSurface> WrapBackendRenderTarget(GrRecordingContext* rContext,
                                         const GrBackendRenderTarget& rt,
                                         GrSurfaceOrigin origin,
                                         SkColorType colorType,
                                         sk_sp<SkColorSpace> colorSpace,
                                         const SkSurfaceProps* props,
                                         RenderTargetReleaseProc relProc,
                                         ReleaseContext releaseContext) {
    auto releaseHelper = skgpu::RefCntedCallback::Make(relProc, releaseContext);
    if (!rContext || !rt.isValid()) {
        return nullptr;
    }
    GrColorType grColorType = SkColorTypeToGrColorType(colorType);
    if (grColorType == GrColorType::kUnknown) {
        return nullptr;
    }
    if (!validate_backend_render_target(rContext->priv().caps(), rt, grColorType)) {
        return nullptr;
    }

    auto proxyProvider = rContext->priv().proxyProvider();
    auto proxy = proxyProvider->wrapBackendRenderTarget(rt, std::move(releaseHelper));
    if (!proxy) {
        return nullptr;
    }

    auto device = rContext->priv().createDevice(grColorType, std::move(proxy), std::move(colorSpace),
                                                origin, SkSurfacePropsCopyOrDefault(props),
                                                skgpu::ganesh::Device::InitContents::kUninit);
    if (!device) {
        return nullptr;
    }
    return sk_make_sp<SkSurface_Ganesh>(std::move(device));
}

GrBackendTexture GetBackendTexture(SkSurface* surface, BackendHandleAccess access) {
    if (surface == nullptr) {
        return GrBackendTexture();
    }
    auto sb = asSB(surface);
    if (!sb->isGaneshBacked()) {
        return GrBackendTexture();
    }
    return static_cast<SkSurface_Ganesh*>(surface)->getBackendTexture(access);
}

GrBackendRenderTarget GetBackendRenderTarget(SkSurface* surface, BackendHandleAccess access) {
    if (surface == nullptr) {
        return GrBackendRenderTarget();
    }
    auto sb = asSB(surface);
    if (!sb->isGaneshBacked()) {
        return GrBackendRenderTarget();
    }
    return static_cast<SkSurface_Ganesh*>(surface)->getBackendRenderTarget(access);
}

void ResolveMSAA(SkSurface* surface) {
    if (!surface) {
        return;
    }
    auto sb = asSB(surface);
    if (!sb->isGaneshBacked()) {
        return;
    }
    static_cast<SkSurface_Ganesh*>(surface)->resolveMSAA();
}

}  // namespace SkSurfaces

namespace skgpu::ganesh {

GrDirectContext::FlushResult Flush(SkSurface* surface) {
    if (!surface) {
        return {false, GrSemaphoresSubmitted::kNo};
    }
    if (auto rContext = surface->recordingContext(); rContext != nullptr) {
        return rContext->asDirectContext()->flush(surface, {});
    }
    return {false, GrSemaphoresSubmitted::kNo};
}

GrDirectContext::FlushResult Flush(sk_sp<SkSurface> surface) { return Flush(surface.get()); }

GrDirectContext::FlushResult FlushAndSubmit(SkSurface* surface) {
    if (!surface) {
        return {false, GrSemaphoresSubmitted::kNo};
    }
    if (auto rContext = surface->recordingContext(); rContext != nullptr) {
        return rContext->asDirectContext()->flushAndSubmit(surface, GrSyncCpu::kNo);
    }
    return {false, GrSemaphoresSubmitted::kNo};
}

GrDirectContext::FlushResult FlushAndSubmit(sk_sp<SkSurface> surface) {
    return FlushAndSubmit(surface.get());
}

}  // namespace skgpu::ganesh
