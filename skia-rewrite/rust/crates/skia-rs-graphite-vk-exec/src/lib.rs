#![forbid(unsafe_code)]

//! Pure safe Rust implementation of Skia Graphite Vulkan execution:
//! - `VulkanSpirvTransforms.cpp` -> [`spirv_transforms`]
//! - `VulkanDescriptorPool.cpp` & `VulkanDescriptorSet.cpp` -> [`descriptor_pool`]
//! - `VulkanComputePipeline.cpp` -> [`compute_pipeline`]
//! - `VulkanGraphicsPipeline.cpp` -> [`graphics_pipeline`]
//! - `VulkanCommandBuffer.cpp` -> [`command_buffer`]
//! - `VulkanResourceProvider.cpp` -> [`resource_provider`]
//! - `VulkanQueueManager.cpp` -> [`queue_manager`]
//! - `vk/precompile/VulkanPrecompileShader.cpp` -> [`precompile_shader`]

pub mod command_buffer;
pub mod compute_pipeline;
pub mod descriptor_pool;
pub mod graphics_pipeline;
pub mod precompile_shader;
pub mod queue_manager;
pub mod resource_provider;
pub mod spirv_transforms;
pub mod vk_constants;
