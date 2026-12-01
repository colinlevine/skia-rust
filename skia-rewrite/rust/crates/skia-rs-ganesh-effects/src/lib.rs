#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.8 (`skia-rs-ganesh-effects`):
//! Ganesh Fragment/Geometry/Xfer Effects & Gradients.
//!
//! Covers all 22 active C++ files in `src/gpu/ganesh/effects/` (20 files) and
//! `src/gpu/ganesh/gradients/` (2 files):
//! - `GrTextureEffect.cpp` -> [`texture_effect`]
//! - `GrBicubicEffect.cpp` -> [`bicubic_effect`]
//! - `GrYUVtoRGBEffect.cpp` -> [`yuv_to_rgb_effect`]
//! - `GrMatrixEffect.cpp`, `GrModulateAtlasCoverageEffect.cpp`,
//!   `GrColorTableEffect.cpp`, `GrBlendFragmentProcessor.cpp`,
//!   `GrSkSLFP.cpp` -> [`simple_effects`]
//! - `GrOvalEffect.cpp`, `GrConvexPolyEffect.cpp`, `GrRRectEffect.cpp`,
//!   `GrPerlinNoise2Effect.cpp` -> [`analytic_effects`]
//! - `GrBezierEffect.cpp`, `GrBitmapTextGeoProc.cpp`,
//!   `GrDistanceFieldGeoProc.cpp`, `GrShadowGeoProc.cpp` -> [`geo_procs`]
//! - `GrPorterDuffXferProcessor.cpp`, `GrCustomXfermode.cpp`,
//!   `GrCoverageSetOpXP.cpp`, `GrDisableColorXP.cpp` -> [`xfer_processors`]
//! - `GrGradientBitmapCache.cpp`, `GrGradientShader.cpp` -> [`gradients`]

pub mod analytic_effects;
pub mod bicubic_effect;
pub mod geo_procs;
pub mod gradients;
pub mod simple_effects;
pub mod texture_effect;
pub mod xfer_processors;
pub mod yuv_to_rgb_effect;
