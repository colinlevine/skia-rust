#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4B Module P4.23 (`skia-rs-graphite-tasks`), covering all 19 C++ source
//! files in Graphite commands, queue management, compute dispatch, draw pass/list/writer, and task
//! graph:
//!
//! - `src/gpu/graphite/RenderPassDesc.cpp` -> [`render_pass_desc`]
//! - `src/gpu/graphite/CommandBuffer.cpp` -> [`command_buffer`]
//! - `src/gpu/graphite/GpuWorkSubmission.cpp` -> [`work_submission`]
//! - `src/gpu/graphite/QueueManager.cpp` -> [`queue_manager`]
//! - `src/gpu/graphite/compute/ComputeStep.cpp` -> [`compute`]
//! - `src/gpu/graphite/compute/DispatchGroup.cpp` -> [`compute`]
//! - `src/gpu/graphite/draw/DrawContext.cpp` -> [`draw_context`]
//! - `src/gpu/graphite/draw/DrawList.cpp` -> [`draw_list`]
//! - `src/gpu/graphite/draw/DrawListLayer.cpp` -> [`draw_list_layer`]
//! - `src/gpu/graphite/draw/DrawPass.cpp` -> [`draw_list`]
//! - `src/gpu/graphite/draw/DrawWriter.cpp` -> [`draw_writer`]
//! - `src/gpu/graphite/task/ClearBuffersTask.cpp` -> [`tasks`]
//! - `src/gpu/graphite/task/ComputeTask.cpp` -> [`tasks`]
//! - `src/gpu/graphite/task/CopyTask.cpp` -> [`tasks`]
//! - `src/gpu/graphite/task/DrawTask.cpp` -> [`tasks`]
//! - `src/gpu/graphite/task/RenderPassTask.cpp` -> [`tasks`]
//! - `src/gpu/graphite/task/SynchronizeToCpuTask.cpp` -> [`tasks`]
//! - `src/gpu/graphite/task/TaskList.cpp` -> [`tasks`]
//! - `src/gpu/graphite/task/UploadTask.cpp` -> [`tasks`]

pub mod command_buffer;
pub mod compute;
pub mod draw_context;
pub mod draw_list;
pub mod draw_list_layer;
pub mod draw_writer;
pub mod queue_manager;
pub mod render_pass_desc;
pub mod tasks;
pub mod types;
pub mod work_submission;
