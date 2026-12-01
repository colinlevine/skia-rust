#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.7 (`skia-rs-ganesh-glsl`), covering all 24 active
//! Ganesh GLSL Builder, Uniform/Varying Handler, Pipeline, and Processor C++ source files
//! in `skia_ganesh_private`:
//!
//! **`src/gpu/ganesh/glsl/` (8 files):**
//! - `GrGLSLBlend.cpp` -> [`blend`]
//! - `GrGLSLFragmentShaderBuilder.cpp` -> [`shader_builder`]
//! - `GrGLSLProgramBuilder.cpp` -> [`program_builder`]
//! - `GrGLSLProgramDataManager.cpp` -> [`uniform_data`]
//! - `GrGLSLShaderBuilder.cpp` -> [`shader_builder`]
//! - `GrGLSLUniformHandler.cpp` -> [`uniform_varying`]
//! - `GrGLSLVarying.cpp` -> [`uniform_varying`]
//! - `GrGLSLVertexGeoBuilder.cpp` -> [`shader_builder`]
//!
//! **`src/gpu/ganesh/` (16 files):**
//! - `GrSPIRVUniformHandler.cpp` -> [`uniform_varying`]
//! - `GrSPIRVVaryingHandler.cpp` -> [`uniform_varying`]
//! - `GrUniformDataManager.cpp` -> [`uniform_data`]
//! - `GrProcessor.cpp` -> [`processor_analysis`]
//! - `GrProcessorAnalysis.cpp` -> [`processor_analysis`]
//! - `GrProcessorSet.cpp` -> [`processor_analysis`]
//! - `GrProcessorUnitTest.cpp` -> [`fragment_processor`]
//! - `GrProgramDesc.cpp` -> [`program_pipeline`]
//! - `GrProgramInfo.cpp` -> [`program_pipeline`]
//! - `GrPipeline.cpp` -> [`program_pipeline`]
//! - `GrPaint.cpp` -> [`processor_analysis`]
//! - `GrGeometryProcessor.cpp` -> [`geometry_processor`]
//! - `GrDefaultGeoProcFactory.cpp` -> [`geometry_processor`]
//! - `GrXferProcessor.cpp` -> [`xfer_processor`]
//! - `GrFragmentProcessor.cpp` -> [`fragment_processor`]
//! - `GrFragmentProcessors.cpp` -> [`fragment_processor`]

pub mod blend;
pub mod fragment_processor;
pub mod geometry_processor;
pub mod processor_analysis;
pub mod program_builder;
pub mod program_pipeline;
pub mod shader_builder;
pub mod types;
pub mod uniform_data;
pub mod uniform_varying;
pub mod xfer_processor;
