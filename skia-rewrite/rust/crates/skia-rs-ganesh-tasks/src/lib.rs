#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.12 (`skia-rs-ganesh-tasks`), covering all 25
//! Ganesh RenderTasks, Flush/RenderPass, DrawingManager, Contexts, and DDL C++ source files:
//!
//! - `GrRenderTask.cpp`, `GrBufferTransferRenderTask.cpp`, `GrBufferUpdateRenderTask.cpp`,
//!   `GrCopyRenderTask.cpp`, `GrTextureResolveRenderTask.cpp`, `GrTransferFromRenderTask.cpp`,
//!   `GrWaitRenderTask.cpp`, `GrWritePixelsRenderTask.cpp` -> [`render_task`]
//! - `GrTTopoSort.h` (used by `GrDrawingManager::sortTasks`) -> [`topo_sort`]
//! - `GrRenderTaskCluster.cpp` -> [`cluster`]
//! - `GrOpsRenderPass.cpp` -> [`ops_render_pass`]
//! - `GrOpFlushState.cpp`, `GrOnFlushResourceProvider.cpp`, `GrMeshDrawTarget.cpp` -> [`flush_state`]
//! - `GrDrawingManager.cpp` -> [`drawing_manager`]
//! - `GrContext_Base.cpp`, `GrContextThreadSafeProxy.cpp`, `GrImageContext.cpp`,
//!   `GrRecordingContext.cpp`, `GrRecordingContextPriv.cpp`, `GrDirectContext.cpp`,
//!   `GrDirectContextPriv.cpp` -> [`contexts`]
//! - `GrDDLContext.cpp`, `GrDDLTask.cpp`, `GrDeferredDisplayList.cpp`,
//!   `GrDeferredDisplayListRecorder.cpp` -> [`ddl`]

pub mod cluster;
pub mod contexts;
pub mod ddl;
pub mod drawing_manager;
pub mod flush_state;
pub mod ops_render_pass;
pub mod render_task;
pub mod topo_sort;
