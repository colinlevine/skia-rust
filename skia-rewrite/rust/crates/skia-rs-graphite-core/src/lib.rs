#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4B Module P4.19 (`skia-rs-graphite-core`), covering 19 Graphite core
//! C++ source files under `src/gpu/graphite/`:
//!
//! - `Caps.cpp` -> [`caps`]
//! - `TextureFormat.cpp` -> [`texture_format`]
//! - `TextureFormatXferFn.cpp` -> [`texture_format_xfer`]
//! - `TextureInfo.cpp` -> [`descriptors`]
//! - `BackendTexture.cpp` -> [`descriptors`]
//! - `BackendSemaphore.cpp` -> [`descriptors`]
//! - `YUVABackendTextures.cpp` -> [`descriptors`]
//! - `GraphiteResourceKey.cpp` -> [`descriptors`]
//! - `Resource.cpp` -> [`resource`]
//! - `ResourceCache.cpp` -> [`resource_cache`]
//! - `ResourceProvider.cpp` -> [`shared_context`]
//! - `ThreadSafeResourceProvider.cpp` -> [`shared_context`]
//! - `ScratchResourceManager.cpp` -> [`scratch_resource_manager`]
//! - `GlobalCache.cpp` -> [`global_cache`]
//! - `ProxyCache.cpp` -> [`proxy_cache`]
//! - `Texture.cpp` -> [`resource`]
//! - `TextureProxy.cpp` -> [`resource`]
//! - `Sampler.cpp` -> [`resource`]
//! - `SharedContext.cpp` -> [`shared_context`]

pub mod caps;
pub mod descriptors;
pub mod global_cache;
pub mod proxy_cache;
pub mod resource;
pub mod resource_cache;
pub mod scratch_resource_manager;
pub mod shared_context;
pub mod texture_format;
pub mod texture_format_xfer;
pub mod types;
