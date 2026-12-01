#![forbid(unsafe_code)]

//! Safe Rust implementation of Phase 4A Module P4.14 (`skia-rs-ganesh-vk-core`),
//! covering all 19 Ganesh Vulkan Core, Caps, Images, RenderPass, Samplers, and
//! DescriptorSet C++ files in `src/gpu/ganesh/vk/`:
//!
//! - `GrVkBackendSemaphore.cpp`, `GrVkBackendSurface.cpp` -> [`backend_surface`]
//! - `GrVkBuffer.cpp` -> [`buffer`]
//! - `GrVkCaps.cpp` -> [`caps`]
//! - `GrVkDescriptorPool.cpp`, `GrVkDescriptorSet.cpp`,
//!   `GrVkDescriptorSetManager.cpp`, `GrVkSemaphore.cpp` -> [`descriptor`]
//! - `GrVkFramebuffer.cpp`, `GrVkRenderPass.cpp` -> [`render_pass`]
//! - `GrVkImage.cpp`, `GrVkImageView.cpp`, `GrVkTexture.cpp`,
//!   `GrVkRenderTarget.cpp`, `GrVkTextureRenderTarget.cpp` -> [`image`]
//! - `GrVkSampler.cpp`, `GrVkSamplerYcbcrConversion.cpp` -> [`sampler`]
//! - `GrVkTypesPriv.cpp`, `GrVkUtil.cpp` -> [`util`]

pub mod backend_surface;
pub mod buffer;
pub mod caps;
pub mod descriptor;
pub mod image;
pub mod render_pass;
pub mod sampler;
pub mod util;
pub mod vk_constants;
