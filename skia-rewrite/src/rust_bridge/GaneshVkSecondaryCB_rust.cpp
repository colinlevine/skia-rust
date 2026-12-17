/*
 * Safe Rust bridge for Phase 6A.7 (`skia-rs-capture-android`), covering:
 * - src/gpu/ganesh/vk/GrVkSecondaryCBDrawContext.cpp
 *
 * Kept in a separate translation unit from CaptureAndroid_rust.cpp so CPU-only
 * builds (`skia_use_vulkan=false`) compile cleanly without Vulkan headers.
 */

#include "include/core/SkTypes.h"
#include "src/rust_bridge/gen/skia_rs_capture_android.h"

#if defined(SK_GANESH) && defined(SK_VULKAN)

#include "include/core/SkCanvas.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkImageInfo.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "include/gpu/ganesh/vk/GrVkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/chromium/GrDeferredDisplayList.h"
#include "include/private/chromium/GrSurfaceCharacterization.h"
#include "include/private/chromium/GrVkSecondaryCBDrawContext.h"
#include "src/core/SkSurfacePriv.h"
#include "src/gpu/ganesh/Device.h"
#include "src/gpu/ganesh/GrContextThreadSafeProxyPriv.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"

#include <memory>
#include <utility>

sk_sp<GrVkSecondaryCBDrawContext> GrVkSecondaryCBDrawContext::Make(GrRecordingContext* rContext,
                                                                   const SkImageInfo& imageInfo,
                                                                   const GrVkDrawableInfo& vkInfo,
                                                                   const SkSurfaceProps* props) {
    GrProxyProvider* gpp = rContext ? rContext->priv().proxyProvider() : nullptr;
    GrResourceProvider* resourceProvider =
            (gpp && !gpp->isAbandoned()) ? gpp->resourceProvider() : nullptr;

    if (!skia_rs_capture_android_vk_secondary_cb_validate_make_ctx(
                rContext != nullptr,
                rContext && rContext->backend() == GrBackendApi::kVulkan,
                gpp ? gpp->isAbandoned() : true,
                resourceProvider != nullptr)) {
        return nullptr;
    }

    sk_sp<GrRenderTarget> rt =
            resourceProvider->wrapVulkanSecondaryCBAsRenderTarget(imageInfo, vkInfo);
    if (!rt) {
        return nullptr;
    }

    SkASSERT(!rt->asTexture());  // A GrRenderTarget that's not textureable
    SkASSERT(!rt->getUniqueKey().isValid());
    // This proxy should be unbudgeted because we're just wrapping an external resource
    SkASSERT(GrBudgetedType::kBudgeted != rt->resourcePriv().budgetedType());

    const GrColorType colorType = SkColorTypeToGrColorType(imageInfo.colorType());
    const int sampleCount = skia_rs_capture_android_vk_secondary_cb_sample_count();
    const bool renderable = gpp->caps()->isFormatAsColorTypeRenderable(
            colorType, GrBackendFormats::MakeVk(vkInfo.fFormat), sampleCount);
    if (!skia_rs_capture_android_vk_secondary_cb_validate_make_target(rt != nullptr, renderable)) {
        return nullptr;
    }

    sk_sp<GrRenderTargetProxy> proxy(
            new GrRenderTargetProxy(std::move(rt),
                                    GrSurfaceProxy::UseAllocator::kNo,
                                    GrRenderTargetProxy::WrapsVkSecondaryCB::kYes));
    if (!proxy) {
        return nullptr;
    }

    SkASSERT(proxy->isInstantiated());

    auto device = rContext->priv().createDevice(SkColorTypeToGrColorType(imageInfo.colorType()),
                                                std::move(proxy),
                                                imageInfo.refColorSpace(),
                                                kTopLeft_GrSurfaceOrigin,
                                                SkSurfacePropsCopyOrDefault(props),
                                                skgpu::ganesh::Device::InitContents::kUninit);
    if (!device) {
        return nullptr;
    }

    return sk_sp<GrVkSecondaryCBDrawContext>(
            new GrVkSecondaryCBDrawContext(std::move(device), props));
}

GrVkSecondaryCBDrawContext::GrVkSecondaryCBDrawContext(sk_sp<skgpu::ganesh::Device> device,
                                                       const SkSurfaceProps* props)
        : fDevice(std::move(device)), fProps(SkSurfacePropsCopyOrDefault(props)) {}

GrVkSecondaryCBDrawContext::~GrVkSecondaryCBDrawContext() {
    SkASSERT(!fDevice);
    SkASSERT(!fCachedCanvas.get());
}

SkCanvas* GrVkSecondaryCBDrawContext::getCanvas() {
    if (!fCachedCanvas) {
        fCachedCanvas = std::make_unique<SkCanvas>(fDevice);
    }
    return fCachedCanvas.get();
}

GrDirectContext::FlushResult GrVkSecondaryCBDrawContext::flush() {
    auto dContext = GrAsDirectContext(fDevice->recordingContext());
    bool flushSuccess = false;
    bool semaphoresSubmitted = false;
    bool submitSuccess = false;

    if (dContext) {
        GrDirectContext::FlushResult result =
                dContext->priv().flushSurface(fDevice->targetProxy());
        flushSuccess = result.fSuccess;
        semaphoresSubmitted = (result.fSubmitted == GrSemaphoresSubmitted::kYes);
        submitSuccess = dContext->submit();
    }

    const CaptureAndroidVkFlushResult combined =
            skia_rs_capture_android_vk_secondary_cb_combine_flush(
                    dContext != nullptr, flushSuccess, semaphoresSubmitted, submitSuccess);
    return {
            combined.success,
            combined.semaphores_submitted ? GrSemaphoresSubmitted::kYes
                                          : GrSemaphoresSubmitted::kNo,
    };
}

bool GrVkSecondaryCBDrawContext::wait(int numSemaphores,
                                      const GrBackendSemaphore waitSemaphores[],
                                      bool deleteSemaphoresAfterWait) {
    return fDevice->wait(numSemaphores, waitSemaphores, deleteSemaphoresAfterWait);
}

void GrVkSecondaryCBDrawContext::releaseResources() {
    fCachedCanvas.reset();
    fDevice.reset();
}

bool GrVkSecondaryCBDrawContext::characterize(GrSurfaceCharacterization* characterization) const {
    auto direct = fDevice->recordingContext()->asDirectContext();
    const SkImageInfo ii = fDevice->imageInfo();
    const CaptureAndroidVkCharFlags flags =
            skia_rs_capture_android_vk_secondary_cb_characterize_flags(
                    direct != nullptr, ii.colorType() == kUnknown_SkColorType);
    if (!flags.valid) {
        return false;
    }

    GrSurfaceProxyView readSurfaceView = fDevice->readSurfaceView();
    const size_t maxResourceBytes = direct->getResourceCacheLimit();

    // We currently don't support textured GrVkSecondaryCBDrawContexts.
    SkASSERT(!readSurfaceView.asTextureProxy());

    const GrBackendFormat format = readSurfaceView.asRenderTargetProxy()->backendFormat();
    const int numSamples = readSurfaceView.asRenderTargetProxy()->numSamples();
    const GrProtected isProtected = readSurfaceView.asRenderTargetProxy()->isProtected();

    characterization->set(
            direct->threadSafeProxy(),
            maxResourceBytes,
            ii,
            format,
            readSurfaceView.origin(),
            numSamples,
            GrSurfaceCharacterization::Textureable(flags.textureable),
            flags.mipmapped ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo,
            GrSurfaceCharacterization::UsesGLFBO0(flags.uses_gl_fbo0),
            GrSurfaceCharacterization::VkRTSupportsInputAttachment(
                    flags.vk_rt_supports_input_attachment),
            GrSurfaceCharacterization::VulkanSecondaryCBCompatible(
                    flags.vulkan_secondary_cb_compatible),
            isProtected,
            this->props());

    return true;
}

bool GrVkSecondaryCBDrawContext::isCompatible(
        const GrSurfaceCharacterization& characterization) const {
    auto dContext = fDevice->recordingContext()->asDirectContext();
    if (!dContext) {
        return false;
    }

    const SkImageInfo ii = fDevice->imageInfo();
    GrSurfaceProxyView readSurfaceView = fDevice->readSurfaceView();
    const size_t maxResourceBytes = dContext->getResourceCacheLimit();
    const GrBackendFormat format = readSurfaceView.asRenderTargetProxy()->backendFormat();
    const int numSamples = readSurfaceView.asRenderTargetProxy()->numSamples();
    const GrProtected isProtected = readSurfaceView.asRenderTargetProxy()->isProtected();

    const CaptureAndroidVkCompatInput input{
            /*has_direct_context=*/true,
            /*char_is_valid=*/characterization.isValid(),
            /*char_vk_secondary_cb_compatible=*/characterization.vulkanSecondaryCBCompatible(),
            /*char_is_textureable=*/characterization.isTextureable(),
            /*char_uses_gl_fbo0=*/characterization.usesGLFBO0(),
            /*device_is_unknown_color_type=*/(ii.colorType() == kUnknown_SkColorType),
            /*char_has_context_info=*/(characterization.contextInfo() != nullptr),
            /*char_context_matches=*/characterization.contextInfo()
                    ? characterization.contextInfo()->priv().matches(dContext)
                    : false,
            /*char_cache_max_resource_bytes=*/characterization.cacheMaxResourceBytes(),
            /*device_max_resource_bytes=*/maxResourceBytes,
            /*char_origin=*/static_cast<int32_t>(characterization.origin()),
            /*device_origin=*/static_cast<int32_t>(readSurfaceView.origin()),
            /*backend_format_matches=*/(characterization.backendFormat() == format),
            /*char_width=*/characterization.width(),
            /*device_width=*/ii.width(),
            /*char_height=*/characterization.height(),
            /*device_height=*/ii.height(),
            /*char_color_type=*/static_cast<int32_t>(characterization.colorType()),
            /*device_color_type=*/static_cast<int32_t>(ii.colorType()),
            /*char_sample_count=*/characterization.sampleCount(),
            /*device_sample_count=*/numSamples,
            /*color_space_equals=*/
            SkColorSpace::Equals(characterization.colorSpace(), ii.colorInfo().colorSpace()),
            /*char_is_protected=*/(characterization.isProtected() == GrProtected::kYes),
            /*device_is_protected=*/(isProtected == GrProtected::kYes),
            /*surface_props_equals=*/(characterization.surfaceProps() == fDevice->surfaceProps()),
    };

    return skia_rs_capture_android_vk_secondary_cb_is_compatible(&input);
}

#ifndef SK_DDL_IS_UNIQUE_POINTER
bool GrVkSecondaryCBDrawContext::draw(sk_sp<const GrDeferredDisplayList> ddl) {
#else
bool GrVkSecondaryCBDrawContext::draw(const GrDeferredDisplayList* ddl) {
#endif
    const bool compatible = ddl && this->isCompatible(ddl->characterization());
    auto direct = compatible ? fDevice->recordingContext()->asDirectContext() : nullptr;
    if (!skia_rs_capture_android_vk_secondary_cb_can_draw(
                ddl != nullptr, compatible, direct != nullptr)) {
        return false;
    }

    GrSurfaceProxyView readSurfaceView = fDevice->readSurfaceView();
    direct->priv().createDDLTask(std::move(ddl), readSurfaceView.asRenderTargetProxyRef());
    return true;
}

#endif  // defined(SK_GANESH) && defined(SK_VULKAN)
