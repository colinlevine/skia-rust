#![forbid(unsafe_code)]

//! Safe Rust implementation for Phase 6A.7 (`skia-rs-capture-android`):
//! - `capture`: `SkCapture`, `SkCaptureCanvas`, `SkCaptureManager`
//! - `android_trace`: `SkAndroidFrameworkTraceUtils`
//! - `android_utils`: `SkAndroidFrameworkUtils`
//! - `animated_image`: `SkAnimatedImage`
//! - `android_image`: `SkImage_AndroidFactories`
//! - `vk_secondary_cb`: `GrVkSecondaryCBDrawContext`

pub mod android_image;
pub mod android_trace;
pub mod android_utils;
pub mod animated_image;
pub mod capture;
pub mod vk_secondary_cb;
