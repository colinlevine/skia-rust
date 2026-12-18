/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-android-ndk` (Sub-Phase 6B P6B.7):
//   - src/gpu/android/AHardwareBufferUtils.cpp
//   - src/gpu/android/AndroidVulkanMemoryAllocator.cpp

#include "include/android/AHardwareBufferUtils.h"
#include "include/android/vk/AndroidVulkanMemoryAllocator.h"
#include "include/gpu/vk/VulkanMemoryAllocator.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/vk/vulkanmemoryallocator/VulkanMemoryAllocatorPriv.h"
#include "src/rust_bridge/gen/skia_rs_android_ndk.h"

#include <cstdint>

// ============================================================================
// 1. AHardwareBufferUtils (`src/gpu/android/AHardwareBufferUtils.cpp`)
// ============================================================================
#if __ANDROID_API__ >= 26

#include <android/hardware_buffer.h>

#if __has_include(<vndk/hardware_buffer.h>)
  // When building for the Android framework, there are formats defined outside of those publicly
  // available in android/hardware_buffer.h.
  #include <vndk/hardware_buffer.h>
  #define HAS_AHB_BGRA8_UNORM
#endif

namespace {

AndroidNdkAhbFormat ahb_format_to_ffi(uint32_t bufferFormat) {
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
#ifdef HAS_AHB_BGRA8_UNORM
        case AHARDWAREBUFFER_FORMAT_B8G8R8A8_UNORM:
            return AndroidNdkAhbFormat_B8G8R8A8Unorm;
#endif
        default:
            return AndroidNdkAhbFormat_Unknown;
    }
}

}  // anonymous namespace

namespace AHardwareBufferUtils {

SkColorType GetSkColorTypeFromBufferFormat(uint32_t bufferFormat) {
#ifdef HAS_AHB_BGRA8_UNORM
    constexpr bool kHasBgra8 = true;
#else
    constexpr bool kHasBgra8 = false;
#endif
    return static_cast<SkColorType>(skia_rs_android_ndk_ahb_to_sk_color_type(
            ahb_format_to_ffi(bufferFormat),
            static_cast<uint32_t>(__ANDROID_API__),
            kHasBgra8));
}

}  // namespace AHardwareBufferUtils

#endif  // __ANDROID_API__ >= 26

// ============================================================================
// 2. AndroidVulkanMemoryAllocator (`src/gpu/android/AndroidVulkanMemoryAllocator.cpp`)
// ============================================================================

namespace SkiaVMA {

sk_sp<skgpu::VulkanMemoryAllocator> Make(const skgpu::VulkanBackendContext& ctx, Options opts) {
    const skgpu::ThreadSafe threadSafe =
            skia_rs_android_ndk_vma_resolve_thread_safe(opts.fThreadSafe)
                    ? skgpu::ThreadSafe::kYes
                    : skgpu::ThreadSafe::kNo;
    return skgpu::VulkanMemoryAllocators::Make(ctx, threadSafe);
}

}  // namespace SkiaVMA
