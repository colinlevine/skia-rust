#![forbid(unsafe_code)]

//! Safe Rust implementation of Phase 4A Module P4.15 (`skia-rs-ganesh-vk-gpu`), covering the 15
//! Ganesh Vulkan CommandBuffer, OpsRenderPass, Pipelines, ResourceProvider, and GrVkGpu C++
//! source files in `src/gpu/ganesh/vk/`:
//!
//! - `GrVkCommandBuffer.cpp`, `GrVkCommandPool.cpp` -> [`command_buffer`]
//! - `GrVkOpsRenderPass.cpp` -> [`ops_render_pass`]
//! - `GrVkPipeline.cpp` -> [`pipeline`]
//! - `GrVkUniformHandler.cpp`, `GrVkVaryingHandler.cpp`, `GrVkPipelineStateDataManager.cpp` ->
//!   [`uniform_varying`]
//! - `GrVkPipelineState.cpp`, `GrVkPipelineStateBuilder.cpp`, `GrVkPipelineStateCache.cpp`,
//!   `GrVkMSAALoadManager.cpp` -> [`pipeline_state`]
//! - `GrVkResourceProvider.cpp` -> [`resource_provider`]
//! - `GrVkContextThreadSafeProxy.cpp`, `GrVkDirectContext.cpp`, `GrVkGpu.cpp` -> [`gpu`]

pub mod command_buffer;
pub mod gpu;
pub mod ops_render_pass;
pub mod pipeline;
pub mod pipeline_state;
pub mod resource_provider;
pub mod uniform_varying;
pub mod vk_constants;
