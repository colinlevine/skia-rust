/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-android-ndk` (Sub-Phase 6B P6B.7):
//   - src/gpu/graphite/surface/Surface_AndroidFactories.cpp

#include "include/core/SkTypes.h"
#include "src/rust_bridge/gen/skia_rs_android_ndk.h"

#if __ANDROID_API__ >= 26

#include "include/android/AHardwareBufferUtils.h"
#include "include/android/graphite/SurfaceAndroid.h"
#include "include/core/SkColorSpace.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/gpu/graphite/Surface.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"

#include <android/hardware_buffer.h>

#include <cstdint>
#include <utility>

using namespace skgpu::graphite;

namespace {

AndroidNdkAhbFormat graphite_ahb_format_to_ffi(uint32_t bufferFormat) {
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
        default:
            return AndroidNdkAhbFormat_Unknown;
    }
}

}  // anonymous namespace

namespace SkSurfaces {

sk_sp<SkSurface> WrapAndroidHardwareBuffer(Recorder* recorder,
                                           AHardwareBuffer* hardwareBuffer,
                                           sk_sp<SkColorSpace> colorSpace,
                                           const SkSurfaceProps* surfaceProps,
                                           BufferReleaseProc releaseP,
                                           ReleaseContext releaseC,
                                           bool fromWindow) {
    AHardwareBuffer_Desc bufferDesc{};
    if (hardwareBuffer) {
        AHardwareBuffer_describe(hardwareBuffer, &bufferDesc);
    }

#if defined(SK_BUILD_FOR_ANDROID_FRAMEWORK)
    constexpr bool kIsFramework = true;
#else
    constexpr bool kIsFramework = false;
#endif

    const AndroidNdkGraphiteAhbSurfacePlan plan = skia_rs_android_ndk_plan_graphite_ahb_surface(
            recorder != nullptr,
            hardwareBuffer != nullptr,
            SkToBool(bufferDesc.usage & AHARDWAREBUFFER_USAGE_GPU_COLOR_OUTPUT),
            SkToBool(bufferDesc.usage & AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE),
            SkToBool(bufferDesc.usage & AHARDWAREBUFFER_USAGE_PROTECTED_CONTENT),
            graphite_ahb_format_to_ffi(bufferDesc.format),
            fromWindow,
            kIsFramework);

    if (!plan.valid) {
        if (plan.invoke_release_on_early_fail && releaseP) {
            releaseP(releaseC);
        }
        return nullptr;
    }

    const SkISize dims = SkISize::Make(bufferDesc.width, bufferDesc.height);
    BackendTexture backendTexture = recorder->createBackendTexture(hardwareBuffer,
                                                                   /* isRenderable= */ true,
                                                                   plan.is_protected,
                                                                   dims,
                                                                   plan.effective_from_window);
    if (!backendTexture.isValid()) {
        if (releaseP) {
            releaseP(releaseC);
        }
        return nullptr;
    }

    // Will call 'releaseP' if SkSurface creation fails.
    return SkSurfaces::WrapBackendTexture(recorder,
                                          backendTexture,
                                          std::move(colorSpace),
                                          surfaceProps,
                                          releaseP,
                                          releaseC);
}

}  // namespace SkSurfaces

#endif  // __ANDROID_API__ >= 26
