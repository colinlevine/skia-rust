/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-android-ndk` (Sub-Phase 6B P6B.7):
//   - src/gpu/ganesh/GrAHardwareBufferImageGenerator.cpp
//   - src/gpu/ganesh/GrAHardwareBufferUtils.cpp
//   - src/gpu/ganesh/gl/AHardwareBufferGL.cpp
//   - src/gpu/ganesh/vk/AHardwareBufferVk.cpp
//   - src/gpu/ganesh/gl/android/GrGLMakeNativeInterface_android.cpp
//     (delegates to `GaneshGlEgl_rust.cpp`; opt-in standalone factory below)
//   - src/gpu/ganesh/image/SkImage_GaneshFactories_Android.cpp
//   - src/gpu/ganesh/surface/SkSurface_AndroidFactories.cpp

#include "include/core/SkTypes.h"
#include "src/rust_bridge/gen/skia_rs_android_ndk.h"

#if defined(SK_BUILD_FOR_ANDROID) && __ANDROID_API__ >= 26

#ifdef SK_GL
#ifndef GL_GLEXT_PROTOTYPES
#define GL_GLEXT_PROTOTYPES
#endif
#ifndef EGL_EGLEXT_PROTOTYPES
#define EGL_EGLEXT_PROTOTYPES
#endif
#endif

#include "include/android/AHardwareBufferUtils.h"
#include "include/android/GrAHardwareBufferUtils.h"
#include "include/android/SkImageAndroid.h"
#include "include/android/SkSurfaceAndroid.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRect.h"
#include "include/core/SkSurface.h"
#include "include/core/SkSurfaceProps.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrExternalTextureGenerator.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/SkImageGanesh.h"
#include "include/gpu/ganesh/SkSurfaceGanesh.h"
#include "include/private/SkAssert.h"
#include "include/private/SkLog.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/gpu/GlobalResourceStats.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/ganesh/GrAHardwareBufferImageGenerator.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/SkGaneshRecorder.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceContext.h"
#include "src/gpu/ganesh/image/SkImage_Ganesh.h"

#ifdef SK_GL
#include "include/gpu/ganesh/gl/GrGLBackendSurface.h"
#include "include/gpu/ganesh/gl/GrGLTypes.h"
#include "src/gpu/ganesh/gl/GrGLDefines.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES/gl.h>
#include <GLES/glext.h>
#endif

#ifdef SK_VULKAN
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "include/gpu/ganesh/vk/GrVkTypes.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "include/private/gpu/vk/SkiaVulkan.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkGpu.h"
#include "src/gpu/vk/VulkanInterface.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#endif

#include <android/hardware_buffer.h>
#include <cinttypes>
#include <cstdint>
#include <utility>

#if __has_include(<vndk/hardware_buffer.h>)
  #include <vndk/hardware_buffer.h>
  #define SKIA_RS_ANDROID_GANESH_HAS_BGRA8
#endif

namespace {

AndroidNdkAhbFormat ganesh_ahb_format_to_ffi(uint32_t bufferFormat) {
    switch (bufferFormat) {
        case AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM:
            return AndroidNdkAhbFormat_R8G8B8A8Unorm;
        case AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM:
            return AndroidNdkAhbFormat_R8G8B8X8Unorm;
#if __ANDROID_API__ >= 34
        case AHARDWAREBUFFER_FORMAT_R10G10B10A10_UNORM:
            return AndroidNdkAhbFormat_R10G10B10A10Unorm;
#endif
        case AHARDWAREBUFFER_FORMAT_R16G16B16A16_FLOAT:
            return AndroidNdkAhbFormat_R16G16B16A16Float;
        case AHARDWAREBUFFER_FORMAT_R5G6B5_UNORM:
            return AndroidNdkAhbFormat_R5G6B5Unorm;
        case AHARDWAREBUFFER_FORMAT_R8G8B8_UNORM:
            return AndroidNdkAhbFormat_R8G8B8Unorm;
        case AHARDWAREBUFFER_FORMAT_R10G10B10A2_UNORM:
            return AndroidNdkAhbFormat_R10G10B10A2Unorm;
#if __ANDROID_API__ >= 33
        case AHARDWAREBUFFER_FORMAT_R8_UNORM:
            return AndroidNdkAhbFormat_R8Unorm;
#endif
#ifdef SKIA_RS_ANDROID_GANESH_HAS_BGRA8
        case AHARDWAREBUFFER_FORMAT_B8G8R8A8_UNORM:
            return AndroidNdkAhbFormat_B8G8R8A8Unorm;
#endif
        default:
            return AndroidNdkAhbFormat_Unknown;
    }
}

AndroidNdkGaneshBackendKind ganesh_backend_to_ffi(GrBackendApi api) {
    switch (api) {
        case GrBackendApi::kOpenGL: return AndroidNdkGaneshBackendKind_OpenGL;
        case GrBackendApi::kVulkan: return AndroidNdkGaneshBackendKind_Vulkan;
        default:                    return AndroidNdkGaneshBackendKind_Other;
    }
}

}  // anonymous namespace

// ============================================================================
// 1. GrAHardwareBufferImageGenerator
// ============================================================================

std::unique_ptr<GrAHardwareBufferImageGenerator> GrAHardwareBufferImageGenerator::Make(
        AHardwareBuffer* graphicBuffer,
        SkAlphaType alphaType,
        sk_sp<SkColorSpace> colorSpace,
        GrSurfaceOrigin surfaceOrigin) {
    AHardwareBuffer_Desc bufferDesc;
    AHardwareBuffer_describe(graphicBuffer, &bufferDesc);

    SkColorType colorType =
            AHardwareBufferUtils::GetSkColorTypeFromBufferFormat(bufferDesc.format);
    SkImageInfo info = SkImageInfo::Make(
            bufferDesc.width, bufferDesc.height, colorType, alphaType, std::move(colorSpace));

    bool createProtectedImage = 0 != (bufferDesc.usage & AHARDWAREBUFFER_USAGE_PROTECTED_CONTENT);
    return std::unique_ptr<GrAHardwareBufferImageGenerator>(new GrAHardwareBufferImageGenerator(
            info, graphicBuffer, alphaType, createProtectedImage, bufferDesc.format, surfaceOrigin));
}

GrAHardwareBufferImageGenerator::GrAHardwareBufferImageGenerator(const SkImageInfo& info,
                                                                 AHardwareBuffer* hardwareBuffer,
                                                                 SkAlphaType /*alphaType*/,
                                                                 bool isProtectedContent,
                                                                 uint32_t bufferFormat,
                                                                 GrSurfaceOrigin surfaceOrigin)
    : GrTextureGenerator(info)
    , fHardwareBuffer(hardwareBuffer)
    , fBufferFormat(bufferFormat)
    , fIsProtectedContent(isProtectedContent)
    , fSurfaceOrigin(surfaceOrigin) {
    AHardwareBuffer_acquire(fHardwareBuffer);
}

GrAHardwareBufferImageGenerator::~GrAHardwareBufferImageGenerator() {
    AHardwareBuffer_release(fHardwareBuffer);
}

GrSurfaceProxyView GrAHardwareBufferImageGenerator::makeView(GrRecordingContext* context) {
    if (context->abandoned()) {
        return {};
    }
    auto direct = context->asDirectContext();
    if (!direct) {
        return {};
    }

    GrBackendFormat backendFormat = GrAHardwareBufferUtils::GetBackendFormat(
            direct, fHardwareBuffer, fBufferFormat, false);
    GrColorType grColorType = SkColorTypeToGrColorType(this->getInfo().colorType());
    int width = this->getInfo().width();
    int height = this->getInfo().height();
    auto proxyProvider = context->priv().proxyProvider();

    AHardwareBuffer* hardwareBuffer = fHardwareBuffer;
    AHardwareBuffer_acquire(hardwareBuffer);

    class AutoAHBRelease {
    public:
        explicit AutoAHBRelease(AHardwareBuffer* ahb) : fAhb(ahb) {}
        AutoAHBRelease(const AutoAHBRelease&) { SkASSERT(0); }
        AutoAHBRelease(AutoAHBRelease&& that) : fAhb(that.fAhb) { that.fAhb = nullptr; }
        ~AutoAHBRelease() { fAhb ? AHardwareBuffer_release(fAhb) : void(); }
        AutoAHBRelease& operator=(AutoAHBRelease&& that) {
            fAhb = std::exchange(that.fAhb, nullptr);
            return *this;
        }
        AutoAHBRelease& operator=(const AutoAHBRelease&) = delete;
        AHardwareBuffer* get() const { return fAhb; }
    private:
        AHardwareBuffer* fAhb;
    };

    sk_sp<GrTextureProxy> texProxy = proxyProvider->createLazyProxy(
            [direct, buffer = AutoAHBRelease(hardwareBuffer)](
                    GrResourceProvider* resourceProvider,
                    const GrSurfaceProxy::LazySurfaceDesc& desc)
                    -> GrSurfaceProxy::LazyCallbackResult {
                GrAHardwareBufferUtils::DeleteImageProc deleteImageProc = nullptr;
                GrAHardwareBufferUtils::UpdateImageProc updateImageProc = nullptr;
                GrAHardwareBufferUtils::TexImageCtx texImageCtx = nullptr;

                bool isProtected = desc.fProtected == GrProtected::kYes;
                GrBackendTexture backendTex = GrAHardwareBufferUtils::MakeBackendTexture(
                        direct,
                        buffer.get(),
                        desc.fDimensions.width(),
                        desc.fDimensions.height(),
                        &deleteImageProc,
                        &updateImageProc,
                        &texImageCtx,
                        isProtected,
                        desc.fFormat,
                        false);
                if (!backendTex.isValid()) {
                    return {};
                }
                SkASSERT(deleteImageProc && texImageCtx);

                sk_sp<GrTexture> tex = resourceProvider->wrapBackendTexture(
                        backendTex, kBorrow_GrWrapOwnership, GrWrapCacheable::kYes, kRead_GrIOType);
                if (!tex) {
                    deleteImageProc(texImageCtx);
                    return {};
                }
                if (deleteImageProc) {
                    tex->setRelease(deleteImageProc, texImageCtx);
                }
                return tex;
            },
            backendFormat,
            {width, height},
            skgpu::Mipmapped::kNo,
            GrMipmapStatus::kNotAllocated,
            GrInternalSurfaceFlags::kReadOnly,
            SkBackingFit::kExact,
            skgpu::Budgeted::kNo,
            GrProtected(fIsProtectedContent),
            GrSurfaceProxy::UseAllocator::kYes,
            "AHardwareBufferImageGenerator_MakeView");

    skgpu::Swizzle readSwizzle = context->priv().caps()->getReadSwizzle(backendFormat, grColorType);
    return GrSurfaceProxyView(std::move(texProxy), fSurfaceOrigin, readSwizzle);
}

GrSurfaceProxyView GrAHardwareBufferImageGenerator::onGenerateTexture(
        GrRecordingContext* context,
        const SkImageInfo& info,
        skgpu::Mipmapped mipmapped,
        GrImageTexGenPolicy texGenPolicy) {
    GrSurfaceProxyView texProxyView = this->makeView(context);
    if (!texProxyView.proxy()) {
        return {};
    }
    SkASSERT(texProxyView.asTextureProxy());

    const AndroidNdkAhbGenerateTexturePlan plan = skia_rs_android_ndk_plan_ahb_generate_texture(
            texGenPolicy == GrImageTexGenPolicy::kDraw,
            mipmapped == skgpu::Mipmapped::kYes,
            texGenPolicy == GrImageTexGenPolicy::kNew_Uncached_Unbudgeted);
    if (plan.return_direct_view) {
        return texProxyView;
    }

    skgpu::Budgeted budgeted = plan.copy_budgeted ? skgpu::Budgeted::kYes : skgpu::Budgeted::kNo;
    return GrSurfaceProxyView::Copy(context,
                                    std::move(texProxyView),
                                    mipmapped,
                                    SkIRect::MakeWH(info.width(), info.height()),
                                    SkBackingFit::kExact,
                                    budgeted,
                                    /*label=*/"AHardwareBufferImageGenerator_GenerateTexture");
}

bool GrAHardwareBufferImageGenerator::onIsValid(SkRecorder* recorder) const {
    if (!recorder) {
        return false;
    }
    const bool isGanesh = recorder->type() == SkRecorder::Type::kGanesh;
    if (!isGanesh) {
        return false;
    }
    auto ctx = static_cast<SkGaneshRecorder*>(recorder)->recordingContext();
    SkASSERT(ctx);
    return skia_rs_android_ndk_is_ahb_generator_valid(
            isGanesh, ganesh_backend_to_ffi(ctx->backend()));
}

// ============================================================================
// 2. GrAHardwareBufferUtils dispatch (`src/gpu/ganesh/GrAHardwareBufferUtils.cpp`)
// ============================================================================

namespace GrAHardwareBufferUtils {

#if !defined(SK_DISABLE_LEGACY_ANDROID_HW_UTILS)
GrBackendFormat GetBackendFormat(GrDirectContext* dContext,
                                 AHardwareBuffer* hardwareBuffer,
                                 uint32_t bufferFormat,
                                 bool requireKnownFormat) {
    GrBackendApi backend = dContext->backend();
    if (backend == GrBackendApi::kOpenGL) {
#ifdef SK_GL
        return GetGLBackendFormat(dContext, bufferFormat, requireKnownFormat);
#else
        return GrBackendFormat();
#endif
    } else if (backend == GrBackendApi::kVulkan) {
#ifdef SK_VULKAN
        return GetVulkanBackendFormat(dContext, hardwareBuffer, bufferFormat, requireKnownFormat);
#else
        return GrBackendFormat();
#endif
    }
    return GrBackendFormat();
}

GrBackendTexture MakeBackendTexture(GrDirectContext* dContext,
                                    AHardwareBuffer* hardwareBuffer,
                                    int width,
                                    int height,
                                    DeleteImageProc* deleteProc,
                                    UpdateImageProc* updateProc,
                                    TexImageCtx* imageCtx,
                                    bool isProtectedContent,
                                    const GrBackendFormat& backendFormat,
                                    bool isRenderable,
                                    bool fromAndroidWindow) {
    SkASSERT(dContext);
    if (!dContext || dContext->abandoned()) {
        return GrBackendTexture();
    }

    if (GrBackendApi::kOpenGL == dContext->backend()) {
#ifdef SK_GL
        return MakeGLBackendTexture(dContext,
                                    hardwareBuffer,
                                    width,
                                    height,
                                    deleteProc,
                                    updateProc,
                                    imageCtx,
                                    isProtectedContent,
                                    backendFormat,
                                    isRenderable);
#else
        return GrBackendTexture();
#endif
    } else {
        SkASSERT(GrBackendApi::kVulkan == dContext->backend());
#ifdef SK_VULKAN
        return MakeVulkanBackendTexture(dContext,
                                        hardwareBuffer,
                                        width,
                                        height,
                                        deleteProc,
                                        updateProc,
                                        imageCtx,
                                        isProtectedContent,
                                        backendFormat,
                                        isRenderable,
                                        fromAndroidWindow);
#else
        return GrBackendTexture();
#endif
    }
}
#endif  // !defined(SK_DISABLE_LEGACY_ANDROID_HW_UTILS)

// ============================================================================
// 3. AHardwareBufferGL (`src/gpu/ganesh/gl/AHardwareBufferGL.cpp`)
// ============================================================================
#ifdef SK_GL

GrBackendFormat GetGLBackendFormat(GrDirectContext* dContext,
                                   uint32_t bufferFormat,
                                   bool requireKnownFormat) {
    if (dContext->backend() != GrBackendApi::kOpenGL) {
        return GrBackendFormat();
    }
#ifdef SKIA_RS_ANDROID_GANESH_HAS_BGRA8
    constexpr bool kHasBgra8 = true;
#else
    constexpr bool kHasBgra8 = false;
#endif
    const AndroidNdkGlBackendFormatPlan plan = skia_rs_android_ndk_ahb_to_gl_backend_format(
            ganesh_ahb_format_to_ffi(bufferFormat),
            static_cast<uint32_t>(__ANDROID_API__),
            kHasBgra8,
            requireKnownFormat);
    switch (plan.kind) {
        case AndroidNdkGlBackendFormatKind_Texture2D:
            return GrBackendFormats::MakeGL(plan.gl_format_enum);
        case AndroidNdkGlBackendFormatKind_External:
            return GrBackendFormats::MakeGLExternal();
        default:
            return GrBackendFormat();
    }
}

namespace {

class GLTextureHelper {
public:
    GLTextureHelper(GrGLuint texID,
                    EGLImageKHR image,
                    EGLDisplay display,
                    GrGLuint texTarget,
                    size_t size,
                    skgpu::Protected isProtected)
        : fTexID(texID)
        , fImage(image)
        , fDisplay(display)
        , fTexTarget(texTarget)
        , fSize(size)
        , fProtected(isProtected) {
        skgpu::GlobalResourceStats::RecordCreateBackendTexture(isProtected, size);
    }

    ~GLTextureHelper() {
        glDeleteTextures(1, &fTexID);
        eglDestroyImageKHR(fDisplay, fImage);
        skgpu::GlobalResourceStats::RecordDeleteBackendTexture(fProtected, fSize);
    }

    void rebind(GrDirectContext* dContext) {
        glBindTexture(fTexTarget, fTexID);
        GLenum status = GL_NO_ERROR;
        if ((status = glGetError()) != GL_NO_ERROR) {
            SKIA_LOG_E("glBindTexture(%#x, %d) failed (%#x)",
                       (int)fTexTarget,
                       (int)fTexID,
                       (int)status);
            return;
        }
        glEGLImageTargetTexture2DOES(fTexTarget, fImage);
        if ((status = glGetError()) != GL_NO_ERROR) {
            SKIA_LOG_E("glEGLImageTargetTexture2DOES failed (%#x)", (int)status);
            return;
        }
        dContext->resetContext(kTextureBinding_GrGLBackendState);
    }

private:
    GrGLuint fTexID;
    EGLImageKHR fImage;
    EGLDisplay fDisplay;
    GrGLuint fTexTarget;
    size_t fSize;
    skgpu::Protected fProtected;
};

void delete_gl_texture(void* context) {
    delete static_cast<GLTextureHelper*>(context);
}

void update_gl_texture(void* context, GrDirectContext* dContext) {
    static_cast<GLTextureHelper*>(context)->rebind(dContext);
}

GrBackendTexture make_gl_backend_texture(GrDirectContext* dContext,
                                         AHardwareBuffer* hardwareBuffer,
                                         int width,
                                         int height,
                                         DeleteImageProc* deleteProc,
                                         UpdateImageProc* updateProc,
                                         TexImageCtx* imageCtx,
                                         bool isProtectedContent,
                                         const GrBackendFormat& backendFormat,
                                         bool isRenderable) {
    while (GL_NO_ERROR != glGetError()) {}

    const auto textureType = backendFormat.textureType();
    const AndroidNdkGlTextureTargetPlan targetPlan = skia_rs_android_ndk_plan_gl_texture_target(
            textureType == GrTextureType::k2D,
            textureType == GrTextureType::kExternal,
            dContext->priv().caps()->shaderCaps()->fExternalTextureSupport,
            isRenderable);
    if (!targetPlan.supported_texture_type) {
        SKIA_LOG_E("Unsupported texture target type: %d\n", (int)textureType);
        return GrBackendTexture();
    }

    EGLClientBuffer clientBuffer = eglGetNativeClientBufferANDROID(hardwareBuffer);
    const AndroidNdkEglImageAttribs a =
            skia_rs_android_ndk_build_egl_image_attribs(isProtectedContent);
    EGLint attribs[] = {a.a0, a.a1, a.a2, a.a3, a.a4};
    EGLDisplay display = eglGetCurrentDisplay();
    EGLImageKHR image = eglCreateImageKHR(
            display, EGL_NO_CONTEXT, EGL_NATIVE_BUFFER_ANDROID, clientBuffer, attribs);
    if (EGL_NO_IMAGE_KHR == image) {
        SKIA_LOG_E("Could not create EGL image, err = (%#x)", (int)eglGetError());
        return GrBackendTexture();
    }

    GrGLuint texID = 0;
    glGenTextures(1, &texID);
    if (!texID) {
        eglDestroyImageKHR(display, image);
        return GrBackendTexture();
    }

    const GrGLuint target = targetPlan.gl_target;
    glBindTexture(target, texID);
    GLenum status = GL_NO_ERROR;
    if ((status = glGetError()) != GL_NO_ERROR) {
        SKIA_LOG_E("glBindTexture failed (%#x)", (int)status);
        glDeleteTextures(1, &texID);
        eglDestroyImageKHR(display, image);
        return GrBackendTexture();
    }
    glEGLImageTargetTexture2DOES(target, image);
    if ((status = glGetError()) != GL_NO_ERROR) {
        SKIA_LOG_E("glEGLImageTargetTexture2DOES failed (%#x)", (int)status);
        glDeleteTextures(1, &texID);
        eglDestroyImageKHR(display, image);
        return GrBackendTexture();
    }
    dContext->resetContext(kTextureBinding_GrGLBackendState);

    GrGLTextureInfo textureInfo;
    textureInfo.fID = texID;
    SkASSERT(backendFormat.isValid());
    textureInfo.fTarget = target;
    textureInfo.fFormat = GrBackendFormats::AsGLFormatEnum(backendFormat);
    textureInfo.fProtected = skgpu::Protected(isProtectedContent);

    const size_t size = GrSurface::ComputeSize(
            backendFormat, {width, height}, /*colorSamplesPerPixel=*/1, skgpu::Mipmapped::kNo);

    *deleteProc = delete_gl_texture;
    *updateProc = update_gl_texture;
    *imageCtx = new GLTextureHelper(texID, image, display, target, size, textureInfo.fProtected);

    return GrBackendTextures::MakeGL(width, height, skgpu::Mipmapped::kNo, textureInfo);
}

bool can_import_protected_content_gl(GrDirectContext* dContext) {
    SkASSERT(GrBackendApi::kOpenGL == dContext->backend());
    static bool hasIt = []() {
        EGLDisplay dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
        const char* exts = eglQueryString(dpy, EGL_EXTENSIONS);
        return skia_rs_android_ndk_egl_has_protected_content(exts);
    }();
    return hasIt;
}

}  // anonymous namespace

GrBackendTexture MakeGLBackendTexture(GrDirectContext* dContext,
                                      AHardwareBuffer* hardwareBuffer,
                                      int width,
                                      int height,
                                      DeleteImageProc* deleteProc,
                                      UpdateImageProc* updateProc,
                                      TexImageCtx* imageCtx,
                                      bool isProtectedContent,
                                      const GrBackendFormat& backendFormat,
                                      bool isRenderable) {
    SkASSERT(dContext);
    if (!dContext || dContext->abandoned()) {
        return GrBackendTexture();
    }
    if (GrBackendApi::kOpenGL != dContext->backend()) {
        return GrBackendTexture();
    }
    if (isProtectedContent && !can_import_protected_content_gl(dContext)) {
        return GrBackendTexture();
    }
    if (isRenderable &&
        !dContext->priv().caps()->isFormatRenderable(backendFormat, /*sampleCount=*/1)) {
        return GrBackendTexture();
    }

    GrBackendTexture tex = make_gl_backend_texture(dContext,
                                                   hardwareBuffer,
                                                   width,
                                                   height,
                                                   deleteProc,
                                                   updateProc,
                                                   imageCtx,
                                                   isProtectedContent,
                                                   backendFormat,
                                                   isRenderable);
    const AndroidNdkGlTextureTargetPlan retryPlan = skia_rs_android_ndk_plan_gl_texture_target(
            backendFormat.textureType() == GrTextureType::k2D,
            backendFormat.textureType() == GrTextureType::kExternal,
            dContext->priv().caps()->shaderCaps()->fExternalTextureSupport,
            isRenderable);
    if (!tex.isValid() && retryPlan.allow_external_fallback_retry) {
        tex = make_gl_backend_texture(dContext,
                                      hardwareBuffer,
                                      width,
                                      height,
                                      deleteProc,
                                      updateProc,
                                      imageCtx,
                                      isProtectedContent,
                                      GrBackendFormats::MakeGLExternal(),
                                      isRenderable);
    }
    return tex;
}

#endif  // SK_GL

// ============================================================================
// 4. AHardwareBufferVk (`src/gpu/ganesh/vk/AHardwareBufferVk.cpp`)
// ============================================================================
#ifdef SK_VULKAN

#define SKIA_RS_VK_CALL(X) gpu->vkInterface()->fFunctions.f##X

GrBackendFormat GetVulkanBackendFormat(GrDirectContext* dContext,
                                       AHardwareBuffer* hardwareBuffer,
                                       uint32_t bufferFormat,
                                       bool requireKnownFormat) {
    if (dContext->backend() != GrBackendApi::kVulkan) {
        SKIA_LOG_E("GrDirectContext is not a Vulkan context.");
        return GrBackendFormat();
    }

    const AndroidNdkVkInitialFormatPlan initial = skia_rs_android_ndk_ahb_to_vk_format(
            ganesh_ahb_format_to_ffi(bufferFormat),
            static_cast<uint32_t>(__ANDROID_API__),
            requireKnownFormat);
    if (initial.kind == AndroidNdkVkFormatPlanKind_Invalid) {
        SKIA_LOG_W("Unknown AHardwareBuffer format %u, but known format required.", bufferFormat);
        return GrBackendFormat();
    }

    GrVkGpu* gpu = static_cast<GrVkGpu*>(dContext->priv().getGpu());
    SkASSERT(gpu);

    const VkFormat initialVkFormat = static_cast<VkFormat>(initial.vk_format);
    const bool isTexturable = (initialVkFormat != VK_FORMAT_UNDEFINED) &&
                              gpu->vkCaps().isVkFormatTexturable(initialVkFormat);
    const AndroidNdkVkFormatPlanKind resolved = skia_rs_android_ndk_resolve_vk_backend_format_step(
            initial.vk_format, isTexturable, gpu->vkCaps().supportsAndroidHWBExternalMemory());
    if (resolved == AndroidNdkVkFormatPlanKind_KnownVkFormat) {
        return GrBackendFormats::MakeVk(initialVkFormat);
    }
    if (resolved == AndroidNdkVkFormatPlanKind_Invalid) {
        SKIA_LOG_E("Vulkan caps do not support Android HWB external memory.");
        return GrBackendFormat();
    }

    VkDevice device = gpu->device();
    VkAndroidHardwareBufferFormatPropertiesANDROID hwbFormatProps;
    VkAndroidHardwareBufferPropertiesANDROID hwbProps;
    if (!skgpu::GetAHardwareBufferProperties(
                &hwbFormatProps, &hwbProps, gpu->vkInterface(), hardwareBuffer, device)) {
        SKIA_LOG_E("Failed to get AHardwareBuffer properties.");
        return GrBackendFormat();
    }

    skgpu::VulkanYcbcrConversionInfo ycbcrConversion;
    skgpu::GetYcbcrConversionInfoFromFormatProps(&ycbcrConversion, hwbFormatProps);
    return GrBackendFormats::MakeVk(ycbcrConversion);
}

namespace {

class VulkanCleanupHelper {
public:
    VulkanCleanupHelper(GrVkGpu* gpu,
                        VkImage image,
                        VkDeviceMemory memory,
                        size_t size,
                        skgpu::Protected isProtected)
        : fDevice(gpu->device())
        , fImage(image)
        , fMemory(memory)
        , fDestroyImage(gpu->vkInterface()->fFunctions.fDestroyImage)
        , fFreeMemory(gpu->vkInterface()->fFunctions.fFreeMemory)
        , fSize(size)
        , fProtected(isProtected) {
        skgpu::GlobalResourceStats::RecordCreateBackendTexture(isProtected, size);
    }

    ~VulkanCleanupHelper() {
        fDestroyImage(fDevice, fImage, nullptr);
        fFreeMemory(fDevice, fMemory, nullptr);
        skgpu::GlobalResourceStats::RecordDeleteBackendTexture(fProtected, fSize);
    }

private:
    VkDevice fDevice;
    VkImage fImage;
    VkDeviceMemory fMemory;
    PFN_vkDestroyImage fDestroyImage;
    PFN_vkFreeMemory fFreeMemory;
    size_t fSize;
    skgpu::Protected fProtected;
};

void delete_vk_image(void* context) {
    delete static_cast<VulkanCleanupHelper*>(context);
}

void update_vk_image(void* /*context*/, GrDirectContext* /*dContext*/) {}

GrBackendTexture make_vk_backend_texture(GrDirectContext* dContext,
                                         AHardwareBuffer* hardwareBuffer,
                                         int width,
                                         int height,
                                         DeleteImageProc* deleteProc,
                                         UpdateImageProc* updateProc,
                                         TexImageCtx* imageCtx,
                                         bool isProtectedContent,
                                         const GrBackendFormat& grBackendFormat,
                                         bool isRenderable,
                                         bool fromAndroidWindow) {
    SkASSERT(dContext->backend() == GrBackendApi::kVulkan);
    GrVkGpu* gpu = static_cast<GrVkGpu*>(dContext->priv().getGpu());
    SkASSERT(gpu);
    SkASSERT(!isProtectedContent || gpu->protectedContext());

    VkPhysicalDevice physicalDevice = gpu->physicalDevice();
    VkDevice device = gpu->device();

    if (!gpu->vkCaps().supportsAndroidHWBExternalMemory()) {
        SKIA_LOG_E("Vulkan caps do not support Android HWB external memory.");
        return GrBackendTexture();
    }

    VkFormat grBackendVkFormat;
    if (!GrBackendFormats::AsVkFormat(grBackendFormat, &grBackendVkFormat)) {
        SKIA_LOG_E("AsVkFormat failed (valid: %d, backend: %u)",
                   grBackendFormat.isValid(),
                   (unsigned)grBackendFormat.backend());
        return GrBackendTexture();
    }

    VkAndroidHardwareBufferFormatPropertiesANDROID hwbFormatProps;
    VkAndroidHardwareBufferPropertiesANDROID hwbProps;
    if (!skgpu::GetAHardwareBufferProperties(
                &hwbFormatProps, &hwbProps, gpu->vkInterface(), hardwareBuffer, device)) {
        SKIA_LOG_E("Failed to get AHardwareBuffer properties.");
        return GrBackendTexture();
    }

    const skgpu::VulkanYcbcrConversionInfo* ycbcrConversion =
            GrBackendFormats::GetVkYcbcrConversionInfo(grBackendFormat);
    if (!ycbcrConversion) {
        SKIA_LOG_E("Failed to get YcbcrConversionInfo from GrBackendFormat.");
        return GrBackendTexture();
    }

    VkImageTiling tiling = VK_IMAGE_TILING_OPTIMAL;
    const bool isFormatRenderable =
            (grBackendVkFormat != VK_FORMAT_UNDEFINED) &&
            gpu->vkCaps().isFormatRenderable(grBackendVkFormat, tiling);

    const AndroidNdkVkAhbImageCreatePlan plan = skia_rs_android_ndk_plan_vk_ahb_image_create(
            gpu->vkCaps().supportsAndroidHWBExternalMemory(),
            static_cast<uint32_t>(grBackendVkFormat),
            static_cast<uint32_t>(hwbFormatProps.format),
            hwbFormatProps.externalFormat,
            ycbcrConversion->isValid(),
            isRenderable,
            isFormatRenderable,
            isProtectedContent);

    if (plan.error != AndroidNdkVkAhbImagePlanError_Ok) {
        switch (plan.error) {
            case AndroidNdkVkAhbImagePlanError_FormatMismatch:
                SKIA_LOG_E("Queried format not consistent with expected format; got: %d, expected: %d",
                           hwbFormatProps.format,
                           grBackendVkFormat);
                break;
            case AndroidNdkVkAhbImagePlanError_NotRenderable:
                SKIA_LOG_E("Renderable texture requested from an AHardwareBuffer which uses a "
                           "VkFormat that Skia cannot render to (VkFormat: %d).\n",
                           grBackendVkFormat);
                break;
            case AndroidNdkVkAhbImagePlanError_InvalidYcbcrForExternal:
                SKIA_LOG_E("YCbCr conversion must be valid when importing an AHardwareBuffer with "
                           "an external format");
                break;
            default:
                SKIA_LOG_E("Vulkan caps do not support Android HWB external memory.");
                break;
        }
        return GrBackendTexture();
    }

    if (plan.import_as_external_format) {
        SkASSERT(SkToBool(VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT & hwbFormatProps.formatFeatures));
        SkASSERT(hwbFormatProps.externalFormat == ycbcrConversion->externalFormat());
    } else {
        SkASSERT(!ycbcrConversion->isValid());
        SkASSERT(gpu->vkCaps().isVkFormatTexturable(grBackendVkFormat));
    }

    VkExternalFormatANDROID externalFormat;
    externalFormat.sType = VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID;
    externalFormat.pNext = nullptr;
    externalFormat.externalFormat = plan.external_format;

    const VkExternalMemoryImageCreateInfo externalMemoryImageInfo{
            VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO,
            &externalFormat,
            plan.handle_types,
    };

    const VkImageCreateInfo imageCreateInfo = {
            VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
            &externalMemoryImageInfo,
            plan.create_flags,
            VK_IMAGE_TYPE_2D,
            grBackendVkFormat,
            {(uint32_t)width, (uint32_t)height, 1},
            1,
            1,
            VK_SAMPLE_COUNT_1_BIT,
            tiling,
            plan.usage_flags,
            VK_SHARING_MODE_EXCLUSIVE,
            0,
            nullptr,
            VK_IMAGE_LAYOUT_UNDEFINED,
    };

    VkImage image;
    VkResult err = SKIA_RS_VK_CALL(CreateImage(device, &imageCreateInfo, nullptr, &image));
    if (VK_SUCCESS != err) {
        SKIA_LOG_E("vkCreateImage failed (err: %d)", err);
        return GrBackendTexture();
    }

    VkPhysicalDeviceMemoryProperties2 phyDevMemProps;
    phyDevMemProps.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_PROPERTIES_2;
    phyDevMemProps.pNext = nullptr;
    SKIA_RS_VK_CALL(GetPhysicalDeviceMemoryProperties2(physicalDevice, &phyDevMemProps));

    skgpu::VulkanAlloc alloc;
    if (!skgpu::AllocateAndBindImageMemory(
                &alloc, image, phyDevMemProps, hwbProps, hardwareBuffer, gpu->vkInterface(), device)) {
        SKIA_LOG_E("AllocateAndBindImageMemory failed.");
        SKIA_RS_VK_CALL(DestroyImage(device, image, nullptr));
        return GrBackendTexture();
    }

    GrVkImageInfo imageInfo;
    imageInfo.fImage = image;
    imageInfo.fAlloc = alloc;
    imageInfo.fImageTiling = tiling;
    imageInfo.fImageLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    imageInfo.fFormat = grBackendVkFormat;
    imageInfo.fLevelCount = 1;
    imageInfo.fCurrentQueueFamily = VK_QUEUE_FAMILY_EXTERNAL;
    imageInfo.fProtected = isProtectedContent ? GrProtected::kYes : GrProtected::kNo;
    imageInfo.fYcbcrConversionInfo = *ycbcrConversion;
    imageInfo.fSharingMode = imageCreateInfo.sharingMode;
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    imageInfo.fPartOfSwapchainOrAndroidWindow = fromAndroidWindow;
#else
    (void)fromAndroidWindow;
#endif

    const size_t size = GrSurface::ComputeSize(
            grBackendFormat, {width, height}, /*colorSamplesPerPixel=*/1, skgpu::Mipmapped::kNo);

    *deleteProc = delete_vk_image;
    *updateProc = update_vk_image;
    *imageCtx = new VulkanCleanupHelper(gpu, image, alloc.fMemory, size, imageInfo.fProtected);

    return GrBackendTextures::MakeVk(width, height, imageInfo);
}

bool can_import_protected_content_vk(GrDirectContext* dContext) {
    SkASSERT(GrBackendApi::kVulkan == dContext->backend());
    return static_cast<GrVkGpu*>(dContext->priv().getGpu())->protectedContext();
}

}  // anonymous namespace

GrBackendTexture MakeVulkanBackendTexture(GrDirectContext* dContext,
                                          AHardwareBuffer* hardwareBuffer,
                                          int width,
                                          int height,
                                          DeleteImageProc* deleteProc,
                                          UpdateImageProc* updateProc,
                                          TexImageCtx* imageCtx,
                                          bool isProtectedContent,
                                          const GrBackendFormat& backendFormat,
                                          bool isRenderable,
                                          bool fromAndroidWindow) {
    SkASSERT(dContext);
    if (!dContext || dContext->abandoned()) {
        SKIA_LOG_E("GrDirectContext is null or abandoned.");
        return GrBackendTexture();
    }
    if (GrBackendApi::kVulkan != dContext->backend()) {
        SKIA_LOG_E("GrDirectContext is not a Vulkan context.");
        return GrBackendTexture();
    }
    if (isProtectedContent && !can_import_protected_content_vk(dContext)) {
        SKIA_LOG_E("Protected content requested but not supported by the context.");
        return GrBackendTexture();
    }
    return make_vk_backend_texture(dContext,
                                   hardwareBuffer,
                                   width,
                                   height,
                                   deleteProc,
                                   updateProc,
                                   imageCtx,
                                   isProtectedContent,
                                   backendFormat,
                                   isRenderable,
                                   fromAndroidWindow);
}

#undef SKIA_RS_VK_CALL

#endif  // SK_VULKAN

}  // namespace GrAHardwareBufferUtils

// ============================================================================
// 5. SkImage_GaneshFactories_Android
// ============================================================================

namespace SkImages {

sk_sp<SkImage> DeferredFromAHardwareBuffer(AHardwareBuffer* graphicBuffer, SkAlphaType at) {
    auto gen = GrAHardwareBufferImageGenerator::Make(
            graphicBuffer, at, nullptr, kTopLeft_GrSurfaceOrigin);
    return DeferredFromTextureGenerator(std::move(gen));
}

sk_sp<SkImage> DeferredFromAHardwareBuffer(AHardwareBuffer* graphicBuffer,
                                           SkAlphaType at,
                                           sk_sp<SkColorSpace> cs,
                                           GrSurfaceOrigin surfaceOrigin) {
    auto gen = GrAHardwareBufferImageGenerator::Make(graphicBuffer, at, cs, surfaceOrigin);
    return DeferredFromTextureGenerator(std::move(gen));
}

sk_sp<SkImage> TextureFromAHardwareBufferWithData(GrDirectContext* dContext,
                                                  const SkPixmap& pixmap,
                                                  AHardwareBuffer* hardwareBuffer,
                                                  GrSurfaceOrigin surfaceOrigin) {
    AHardwareBuffer_Desc bufferDesc;
    AHardwareBuffer_describe(hardwareBuffer, &bufferDesc);

    if (!SkToBool(bufferDesc.usage & AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE)) {
        return nullptr;
    }

    GrBackendFormat backendFormat = GrAHardwareBufferUtils::GetBackendFormat(
            dContext, hardwareBuffer, bufferDesc.format, true);
    if (!backendFormat.isValid()) {
        return nullptr;
    }

    GrAHardwareBufferUtils::DeleteImageProc deleteImageProc = nullptr;
    GrAHardwareBufferUtils::UpdateImageProc updateImageProc = nullptr;
    GrAHardwareBufferUtils::TexImageCtx deleteImageCtx = nullptr;

    const bool isRenderable = SkToBool(bufferDesc.usage & AHARDWAREBUFFER_USAGE_GPU_FRAMEBUFFER);
    GrBackendTexture backendTexture = GrAHardwareBufferUtils::MakeBackendTexture(
            dContext,
            hardwareBuffer,
            bufferDesc.width,
            bufferDesc.height,
            &deleteImageProc,
            &updateImageProc,
            &deleteImageCtx,
            false,
            backendFormat,
            isRenderable);
    if (!backendTexture.isValid()) {
        return nullptr;
    }
    SkASSERT(deleteImageProc);

    auto releaseHelper = skgpu::RefCntedCallback::Make(deleteImageProc, deleteImageCtx);
    SkColorType colorType =
            AHardwareBufferUtils::GetSkColorTypeFromBufferFormat(bufferDesc.format);
    GrColorType grColorType = SkColorTypeToGrColorType(colorType);

    GrProxyProvider* proxyProvider = dContext->priv().proxyProvider();
    if (!proxyProvider) {
        return nullptr;
    }

    sk_sp<GrTextureProxy> proxy = proxyProvider->wrapBackendTexture(
            backendTexture,
            kBorrow_GrWrapOwnership,
            GrWrapCacheable::kNo,
            kRW_GrIOType,
            std::move(releaseHelper));
    if (!proxy) {
        return nullptr;
    }

    skgpu::Swizzle swizzle = dContext->priv().caps()->getReadSwizzle(backendFormat, grColorType);
    GrSurfaceProxyView framebufferView(std::move(proxy), surfaceOrigin, swizzle);
    SkColorInfo colorInfo = pixmap.info().colorInfo().makeColorType(colorType);
    sk_sp<SkImage> image = sk_make_sp<SkImage_Ganesh>(
            sk_ref_sp(dContext), kNeedNewImageUniqueID, framebufferView, std::move(colorInfo));
    if (!image || dContext->abandoned()) {
        return nullptr;
    }

    skgpu::ganesh::SurfaceContext surfaceContext(
            dContext, std::move(framebufferView), image->imageInfo().colorInfo());
    if (!surfaceContext.writePixels(dContext, pixmap, {0, 0})) {
        return nullptr;
    }

    GrDirectContext::FlushResult result = dContext->priv().flushSurface(
            surfaceContext.asSurfaceProxy(),
            SkSurfaces::BackendSurfaceAccess::kNoAccess,
            {},
            nullptr);
    if (!result.fSuccess) {
        return nullptr;
    }

    return image;
}

}  // namespace SkImages

// ============================================================================
// 6. SkSurface_AndroidFactories
// ============================================================================

namespace SkSurfaces {

sk_sp<SkSurface> WrapAndroidHardwareBuffer(GrDirectContext* dContext,
                                           AHardwareBuffer* hardwareBuffer,
                                           GrSurfaceOrigin origin,
                                           sk_sp<SkColorSpace> colorSpace,
                                           const SkSurfaceProps* surfaceProps,
                                           bool fromWindow) {
    AHardwareBuffer_Desc bufferDesc;
    AHardwareBuffer_describe(hardwareBuffer, &bufferDesc);

    const AndroidNdkGaneshAhbSurfaceUsageStatus usageStatus =
            skia_rs_android_ndk_validate_ganesh_ahb_surface_usage(
                    SkToBool(bufferDesc.usage & AHARDWAREBUFFER_USAGE_GPU_COLOR_OUTPUT),
                    SkToBool(bufferDesc.usage & AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE));
    if (usageStatus == AndroidNdkGaneshAhbSurfaceUsageStatus_MissingColorOutput) {
        SkDebugf("%s failed due buffer lacking AHARDWAREBUFFER_USAGE_GPU_COLOR_OUTPUT usage bit",
                 __func__);
        return nullptr;
    }
    if (usageStatus == AndroidNdkGaneshAhbSurfaceUsageStatus_MissingSampledImage) {
        SkDebugf("%s failed due buffer lacking AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE usage bit",
                 __func__);
        return nullptr;
    }

    GrBackendFormat backendFormat = GrAHardwareBufferUtils::GetBackendFormat(
            dContext, hardwareBuffer, bufferDesc.format, true);
    if (!backendFormat.isValid()) {
        SkDebugf("%s requires a known format, but failed due not finding a valid backend format for"
                 " %" PRIu32 ".",
                 __func__,
                 bufferDesc.format);
        return nullptr;
    }

    GrAHardwareBufferUtils::DeleteImageProc deleteImageProc = nullptr;
    GrAHardwareBufferUtils::UpdateImageProc updateImageProc = nullptr;
    GrAHardwareBufferUtils::TexImageCtx deleteImageCtx = nullptr;

    const bool isProtectedContent =
            SkToBool(bufferDesc.usage & AHARDWAREBUFFER_USAGE_PROTECTED_CONTENT);
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    constexpr bool kIsFramework = true;
#else
    constexpr bool kIsFramework = false;
#endif
    const bool fromWindowLocal =
            skia_rs_android_ndk_effective_from_window(fromWindow, kIsFramework);

    GrBackendTexture backendTexture = GrAHardwareBufferUtils::MakeBackendTexture(
            dContext,
            hardwareBuffer,
            bufferDesc.width,
            bufferDesc.height,
            &deleteImageProc,
            &updateImageProc,
            &deleteImageCtx,
            isProtectedContent,
            backendFormat,
            true,
            fromWindowLocal);
    if (!backendTexture.isValid()) {
        SkDebugf("%s failed due to backend texture creation failing", __func__);
        return nullptr;
    }

    SkColorType colorType =
            AHardwareBufferUtils::GetSkColorTypeFromBufferFormat(bufferDesc.format);

    return SkSurfaces::WrapBackendTexture(dContext,
                                          backendTexture,
                                          origin,
                                          0,
                                          colorType,
                                          std::move(colorSpace),
                                          surfaceProps,
                                          deleteImageProc,
                                          deleteImageCtx);
}

}  // namespace SkSurfaces

#endif  // defined(SK_BUILD_FOR_ANDROID) && __ANDROID_API__ >= 26
