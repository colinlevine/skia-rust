#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's shared Vulkan GPU support (`skia_shared_vk_sources`
//! and `skia_vma_sources`).
//!
//! Ports the 7 active C++ files in `src/gpu/vk/`:
//! - `VulkanExtensions.cpp` -> [`extensions`]
//! - `VulkanInterface.cpp` -> [`interface`]
//! - `VulkanMemory.cpp` -> [`memory`]
//! - `VulkanMutableTextureState.cpp` -> [`mutable_texture_state`]
//! - `VulkanPreferredFeatures.cpp` -> [`preferred_features`]
//! - `VulkanUtilsPriv.cpp` -> [`utils`]
//! - `vulkanmemoryallocator/VulkanAMDMemoryAllocator.cpp` -> [`vma`]

pub mod extensions;
pub mod interface;
pub mod memory;
pub mod mutable_texture_state;
pub mod preferred_features;
pub mod utils;
pub mod vk_types;
pub mod vma;
