#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4B Module P4.20 (`skia-rs-graphite-shaders`), covering all 12
//! Graphite shader, paint-key, serialization, pipeline, and SkSL module C++ files:
//!
//! 1. `src/gpu/graphite/ShaderCodeDictionary.cpp` -> [`shader_code_dict`]
//! 2. `src/gpu/graphite/ShaderInfo.cpp` -> [`shader_info`]
//! 3. `src/gpu/graphite/PaintParams.cpp` -> [`paint_params`]
//! 4. `src/gpu/graphite/PaintParamsKey.cpp` -> [`paint_params_key`]
//! 5. `src/gpu/graphite/KeyContext.cpp` -> [`key_context`]
//! 6. `src/gpu/graphite/KeyHelpers.cpp` -> [`key_helpers`]
//! 7. `src/gpu/graphite/RuntimeEffectDictionary.cpp` -> [`runtime_effect_dict`]
//! 8. `src/gpu/graphite/SerializationUtils.cpp` -> [`serialization_utils`]
//! 9. `src/gpu/graphite/GraphicsPipeline.cpp` -> [`pipelines`]
//! 10. `src/gpu/graphite/ComputePipeline.cpp` -> [`pipelines`]
//! 11. `src/gpu/graphite/PipelineManager.cpp` -> [`pipelines`]
//! 12. `src/sksl/SkSLGraphiteModules.cpp` -> [`graphite_modules`]

pub mod graphite_modules;
pub mod key_context;
pub mod key_helpers;
pub mod paint_params;
pub mod paint_params_key;
pub mod pipelines;
pub mod runtime_effect_dict;
pub mod serialization_utils;
pub mod shader_code_dict;
pub mod shader_info;
pub mod types;
