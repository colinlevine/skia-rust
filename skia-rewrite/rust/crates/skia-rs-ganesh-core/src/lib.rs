#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.5 (`skia-rs-ganesh-core`), covering all 26 active
//! Ganesh Core & Mock C++ source files in `skia_ganesh_private`:
//!
//! - `GrAuditTrail.cpp` -> [`audit_trail`]
//! - `GrBackendSemaphore.cpp`, `GrBackendSurface.cpp`, `GrSurfaceCharacterization.cpp`,
//!   `GrYUVABackendTextures.cpp` -> [`backend_surface`]
//! - `GrBackendUtils.cpp`, `GrUtil.cpp` -> [`util`]
//! - `GrCaps.cpp` -> [`caps`]
//! - `GrColorInfo.cpp`, `GrImageInfo.cpp` -> [`color_info`]
//! - `GrColorSpaceXform.cpp` -> [`color_space_xform`]
//! - `GrDataUtils.cpp` -> [`data_utils`]
//! - `GrDistanceFieldGenFromVector.cpp` -> [`distance_field`]
//! - `GrDriverBugWorkarounds.cpp` -> [`driver_bug_workarounds`]
//! - `GrMemoryPool.cpp` -> [`memory_pool`]
//! - `GrPersistentCacheUtils.cpp` -> [`persistent_cache`]
//! - `GrShaderCaps.cpp` -> [`shader_caps`]
//! - `GrShaderVar.cpp` -> [`shader_var`]
//! - `GrStencilSettings.cpp` -> [`stencil_settings`]
//! - `GrStyle.cpp` -> [`style`]
//! - `GrTestUtils.cpp` -> [`test_utils`]
//! - `SkGr.cpp` -> [`skgr`]
//! - `mock/{GrMockBackendSurface,GrMockCaps,GrMockGpu,GrMockTypes}.cpp` -> [`mock`]

pub mod audit_trail;
pub mod backend_surface;
pub mod caps;
pub mod color_info;
pub mod color_space_xform;
pub mod data_utils;
pub mod distance_field;
pub mod driver_bug_workarounds;
pub mod memory_pool;
pub mod mock;
pub mod persistent_cache;
pub mod shader_caps;
pub mod shader_var;
pub mod skgr;
pub mod stencil_settings;
pub mod style;
pub mod test_utils;
pub mod types;
pub mod util;
