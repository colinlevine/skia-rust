#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4B Module P4.25 (`skia-rs-graphite-vk-core`), covering 13 Graphite
//! Vulkan C++ source files under `src/gpu/graphite/vk/`:
//!
//! - `VulkanBackendSemaphore.cpp` -> [`texture_info`]
//! - `VulkanBackendTexture.cpp` -> [`texture_info`]
//! - `VulkanTextureInfo.cpp` -> [`texture_info`]
//! - `VulkanBuffer.cpp` -> [`resources`]
//! - `VulkanCaps.cpp` -> [`caps`]
//! - `VulkanFramebuffer.cpp` -> [`render_pass`]
//! - `VulkanGraphiteUtils.cpp` -> [`utils`]
//! - `VulkanImageView.cpp` -> [`resources`]
//! - `VulkanRenderPass.cpp` -> [`render_pass`]
//! - `VulkanSampler.cpp` -> [`resources`]
//! - `VulkanSharedContext.cpp` -> [`resources`]
//! - `VulkanTexture.cpp` -> [`resources`]
//! - `VulkanYcbcrConversion.cpp` -> [`ycbcr`]

pub mod caps;
pub mod render_pass;
pub mod resources;
pub mod texture_info;
pub mod utils;
pub mod vk_constants;
pub mod ycbcr;
