#![forbid(unsafe_code)]

//! Safe Rust implementation of Phase 4A Module P4.17 (`skia-rs-ganesh-gl-gpu`), covering the 17
//! Ganesh OpenGL/EGL GPU, Programs, Buffers, RenderTargets, OpsRenderPass, and Shader Builder
//! C++ source files in `src/gpu/ganesh/gl/`:
//!
//! - `GrGLAttachment.cpp`, `GrGLBuffer.cpp`, `GrGLTexture.cpp`, `GrGLRenderTarget.cpp`,
//!   `GrGLTextureRenderTarget.cpp`, `GrGLSemaphore.cpp`, `GrGLFinishCallbacks.cpp` -> [`resources`]
//! - `GrGLVertexArray.cpp` -> [`vertex_array`]
//! - `GrGLUniformHandler.cpp`, `GrGLProgramDataManager.cpp`, `GrGLProgram.cpp`,
//!   `GrGLGpuProgramCache.cpp` -> [`programs`]
//! - `builders/GrGLProgramBuilder.cpp`, `builders/GrGLShaderStringBuilder.cpp` -> [`builders`]
//! - `GrGLOpsRenderPass.cpp` -> [`ops_render_pass`]
//! - `GrGLDirectContext.cpp`, `GrGLGpu.cpp` -> [`gpu_state`]

pub mod builders;
pub mod executor;
pub mod gl_constants;
pub mod gpu_state;
pub mod ops_render_pass;
pub mod programs;
pub mod resources;
pub mod vertex_array;
