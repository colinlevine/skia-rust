//! Safe Rust port of Android NDK, AHardwareBuffer, and Oboe audio logic
//! (Sub-Phase 6B `P6B.7`).
//!
//! Covers all pure logic for:
//! - `src/ports/SkLog_android.cpp` (`log`)
//! - `src/ports/SkNDKConversions.cpp` (`ndk_conversions`)
//! - `src/ports/SkImageEncoder_NDK.cpp` & `src/ports/SkImageGeneratorNDK.cpp` (`ndk_images`)
//! - `src/ports/SkFontMgr_android_ndk.cpp` (`fontmgr_ndk`)
//! - `modules/audioplayer/SkAudioPlayer_oboe.cpp` (`audio_oboe`)
//! - `src/gpu/android/AHardwareBufferUtils.cpp`, `AndroidVulkanMemoryAllocator.cpp`,
//!   and `src/gpu/graphite/surface/Surface_AndroidFactories.cpp` (`ahb`)
//! - `src/gpu/ganesh/GrAHardwareBufferImageGenerator.cpp`, `GrAHardwareBufferUtils.cpp`,
//!   `AHardwareBufferGL.cpp`, `AHardwareBufferVk.cpp`,
//!   `GrGLMakeNativeInterface_android.cpp`,
//!   `SkImage_GaneshFactories_Android.cpp`, and `SkSurface_AndroidFactories.cpp`
//!   (`gpu_android`)

#![forbid(unsafe_code)]

pub mod ahb;
pub mod audio_oboe;
pub mod fontmgr_ndk;
pub mod gpu_android;
pub mod log;
pub mod ndk_conversions;
pub mod ndk_images;
