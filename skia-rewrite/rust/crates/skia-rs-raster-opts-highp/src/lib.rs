#![forbid(unsafe_code)]

//! Safe Rust port of Skia's complete `highp` (32-bit `f32`) software
//! `SkRasterPipeline` stage engine and SkRP runtime-effect bytecode interpreter
//! (`src/opts/SkRasterPipeline_opts.h`).
//!
//! Processes scanlines in 8-pixel (`[f32; 8]` / `[i32; 8]` / `[u32; 8]`) auto-vectorizable
//! chunks matching Skia's AVX2 (`ml3`) stride (`N = 8`) across all 528 ops listed in
//! `SK_RASTER_PIPELINE_OPS_ALL` (`src/core/SkRasterPipelineOpList.h`).

pub mod blend;
pub mod math;
pub mod memory;
pub mod ops;
pub mod pipeline;
pub mod skrp_vm;

#[cfg(test)]
mod tests;

pub use memory::{HighpMemory, SliceMemory, TraceEvent};
pub use ops::{
    has_highp_op, BinaryOpKind, GatherDesc, HighpOp, HighpStage, HotFloatBinOp, HotFloatUnaryOp,
    HotIntBinOp, IndirectDesc, MipmapField, PerlinNoiseParams, SamplerField, ShuffleDesc,
    SwizzleCopyDesc, TernaryOpKind, TileParams, TraceVarDesc, TransferFn, UnaryOpKind, HIGHP_N,
    JUST_RETURN_TAG, NUM_HIGHP_OPS, SLOT_BYTES,
};
#[cfg(target_arch = "x86_64")]
pub use pipeline::run_pipeline_avx2;
pub use pipeline::{compile_program, run_chunk, run_pipeline, CompiledHighpProgram, HighpRegs};
