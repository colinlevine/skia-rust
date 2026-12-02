#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4B Module P4.27 (`skia-rs-graphite-dawn`), covering all 15
//! Graphite Dawn C++ source files under `src/gpu/graphite/dawn/`:
//!
//! - `DawnAsyncWait.cpp` -> [`command_queue`]
//! - `DawnBackendTexture.cpp` -> [`texture_info`]
//! - `DawnBuffer.cpp` -> [`resources`]
//! - `DawnCaps.cpp` -> [`caps`]
//! - `DawnCommandBuffer.cpp` -> [`command_queue`]
//! - `DawnComputePipeline.cpp` -> [`pipelines`]
//! - `DawnErrorChecker.cpp` -> [`command_queue`]
//! - `DawnGraphicsPipeline.cpp` -> [`pipelines`]
//! - `DawnGraphiteUtils.cpp` -> [`formats`], [`ycbcr`]
//! - `DawnQueueManager.cpp` -> [`command_queue`]
//! - `DawnResourceProvider.cpp` -> [`resources`]
//! - `DawnSampler.cpp` -> [`resources`]
//! - `DawnSharedContext.cpp` -> [`resources`]
//! - `DawnTexture.cpp` -> [`resources`]
//! - `DawnTextureInfo.cpp` -> [`texture_info`]

pub mod caps;
pub mod command_queue;
pub mod formats;
pub mod pipelines;
pub mod resources;
pub mod texture_info;
pub mod wgpu_constants;
pub mod ycbcr;
