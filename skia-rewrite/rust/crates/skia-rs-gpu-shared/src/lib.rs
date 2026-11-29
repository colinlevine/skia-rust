#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.1 (`skia-rs-gpu-shared`), covering all 18 active
//! shared GPU C++ source files in `skia_shared_gpu_sources`:
//!
//! - `src/gpu/Blend.cpp` -> [`blend`]
//! - `src/gpu/BlendFormula.cpp` -> [`blend_formula`]
//! - `src/gpu/BlurUtils.cpp` -> [`blur_utils`]
//! - `src/gpu/DataUtils.cpp` -> [`data_utils`]
//! - `src/gpu/DitherUtils.cpp` -> [`dither_utils`]
//! - `src/gpu/GlobalResourceStats.cpp` -> [`global_resource_stats`]
//! - `src/gpu/GradientBitmap.cpp` -> [`gradient_bitmap`]
//! - `src/gpu/MutableTextureState.cpp` -> [`mutable_texture_state`]
//! - `src/gpu/RectanizerPow2.cpp` -> [`rectanizer_pow2`]
//! - `src/gpu/RectanizerSkyline.cpp` -> [`rectanizer_skyline`]
//! - `src/gpu/ResourceKey.cpp` -> [`resource_key`]
//! - `src/gpu/ShaderErrorHandler.cpp` -> [`shader_error_handler`]
//! - `src/gpu/SkBackingFit.cpp` -> [`backing_fit`]
//! - `src/gpu/SkSLToBackend.cpp` -> [`sksl_to_backend`]
//! - `src/gpu/Swizzle.cpp` -> [`swizzle`]
//! - `src/gpu/TiledTextureUtils.cpp` -> [`tiled_texture_utils`]
//! - `src/gpu/tessellate/FixedCountBufferUtils.cpp` -> [`fixed_count_buffer_utils`]
//! - `src/gpu/tessellate/Tessellation.cpp` -> [`tessellation`]

pub mod backing_fit;
pub mod blend;
pub mod blend_formula;
pub mod blur_utils;
pub mod data_utils;
pub mod dither_utils;
pub mod fixed_count_buffer_utils;
pub mod global_resource_stats;
pub mod gradient_bitmap;
pub mod mutable_texture_state;
pub mod rectanizer_pow2;
pub mod rectanizer_skyline;
pub mod resource_key;
pub mod shader_error_handler;
pub mod sksl_to_backend;
pub mod swizzle;
pub mod tessellation;
pub mod tiled_texture_utils;
