#![forbid(unsafe_code)]

//! Safe Rust core logic for Skia's Apple (macOS / iOS) platform ports (`P6B.9`):
//!
//! - CoreText font manager, typeface, scaler context (`SkFontMgr_mac_ct`,
//!   `SkTypeface_mac_ct`, `SkScalerContext_mac_ct`)
//! - CoreText / CoreGraphics font & image utilities (`SkCTFont`,
//!   `SkCTFontCreateExactCopy`, `SkCreateCGImageRef`)
//! - ImageIO / CoreGraphics image generator (`SkImageGeneratorCG`)
//! - CoreText text shaper (`SkShaper_coretext`)
//! - Apple CoreFoundation Unicode backend (`SkUnicode_apple`)
//! - macOS / iOS executable path, audio player, and OpenGL interface helpers
//!   (`SkGetExecutablePath_mac`, `SkAudioPlayer_mac`, `GrGLMakeNativeInterface_mac`,
//!   `GrGLMakeNativeInterface_iOS`).

pub mod cg_utils;
pub mod ct_font;
pub mod font_style;
pub mod image_cg;
pub mod platform_misc;
pub mod scaler_ct;
pub mod shaper_ct;
pub mod unicode_apple;
