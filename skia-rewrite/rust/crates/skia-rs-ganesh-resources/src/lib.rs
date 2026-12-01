#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.6 (`skia-rs-ganesh-resources`), covering all 28 active
//! Ganesh resource, cache, allocator, buffer pool, GPU, and proxy C++ source files:
//!
//! - `src/gpu/ganesh/GrResourceAllocator.cpp` -> [`resource_allocator`]
//! - `src/gpu/ganesh/GrResourceCache.cpp` -> [`resource_cache`]
//! - `src/gpu/ganesh/GrThreadSafeCache.cpp` -> [`thread_safe_cache`]
//! - `src/gpu/ganesh/GrThreadSafePipelineBuilder.cpp` -> [`thread_safe_cache`]
//! - `src/gpu/ganesh/GrBufferAllocPool.cpp` -> [`buffer_pools`]
//! - `src/gpu/ganesh/GrRingBuffer.cpp` -> [`buffer_pools`]
//! - `src/gpu/ganesh/GrStagingBufferManager.cpp` -> [`buffer_pools`]
//! - `src/gpu/ganesh/GrVertexChunkArray.cpp` -> [`buffer_pools`]
//! - `src/gpu/ganesh/GrEagerVertexAllocator.cpp` -> [`buffer_pools`]
//! - `src/gpu/ganesh/GrMeshBuffers.cpp` -> [`buffer_pools`]
//! - `src/gpu/ganesh/GrClientMappedBufferManager.cpp` -> [`buffer_pools`]
//! - `src/gpu/ganesh/GrAttachment.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrGpu.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrGpuBuffer.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrGpuResource.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrManagedResource.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrRenderTarget.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrResourceProvider.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrSurface.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrTexture.cpp` -> [`gpu_resources`]
//! - `src/gpu/ganesh/GrSurfaceProxy.cpp` -> [`proxies`]
//! - `src/gpu/ganesh/GrTextureProxy.cpp` -> [`proxies`]
//! - `src/gpu/ganesh/GrTextureProxyCacheAccess.cpp` -> [`proxies`]
//! - `src/gpu/ganesh/GrRenderTargetProxy.cpp` -> [`proxies`]
//! - `src/gpu/ganesh/GrTextureRenderTargetProxy.cpp` -> [`proxies`]
//! - `src/gpu/ganesh/GrSurfaceProxyView.cpp` -> [`proxies`]
//! - `src/gpu/ganesh/GrYUVATextureProxies.cpp` -> [`proxies`]
//! - `src/gpu/ganesh/GrProxyProvider.cpp` -> [`proxies`]

pub mod buffer_pools;
pub mod gpu_resources;
pub mod proxies;
pub mod resource_allocator;
pub mod resource_cache;
pub mod thread_safe_cache;
