#![forbid(unsafe_code)]

//! Safe Rust runtime cache, discardable memory pool, cached data state machine,
//! resource cache, YUV planes cache, and compressed texture decompression
//! utilities (Phase 6A.4: `skia-rs-runtime-cache`).
//!
//! Covers all 7 upstream C++ files:
//! - `src/lazy/SkDiscardableMemoryPool.cpp` (`discardable_pool`)
//! - `src/ports/SkDiscardableMemory_none.cpp` (`discardable_pool`)
//! - `src/core/SkCachedData.cpp` (`cached_data`)
//! - `src/core/SkResourceCache.cpp` (`resource_cache`, `checksum`)
//! - `src/core/SkSynchronizedResourceCache.cpp` (`resource_cache`)
//! - `src/core/SkYUVPlanesCache.cpp` (`yuv_planes_cache`)
//! - `src/core/SkCompressedDataUtils.cpp` (`compressed_data`)

pub mod cached_data;
pub mod checksum;
pub mod compressed_data;
pub mod discardable_pool;
pub mod resource_cache;
pub mod yuv_planes_cache;
