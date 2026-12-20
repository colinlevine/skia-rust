#![forbid(unsafe_code)]

//! Safe Rust port of Skia's `lowp` (16-bit fixed-point / `u16`) software
//! `SkRasterPipeline` stage engine (`src/opts/SkRasterPipeline_opts.h`, `namespace lowp`).
//!
//! Processes scanlines in 16-pixel (`[u16; 16]` / `[f32; 16]`) auto-vectorizable chunks,
//! matching upstream `SkRasterPipeline_opts.h` bit-for-bit across all 110 ops listed in
//! `SK_RASTER_PIPELINE_OPS_LOWP` (`src/core/SkRasterPipelineOpList.h`).

pub mod blend;
pub mod math;
pub mod memory;
pub mod ops;
pub mod pipeline;

#[cfg(test)]
mod tests;

pub use memory::{LowpMemory, SliceMemory};
pub use ops::{has_lowp_op, GatherDesc, LowpOp, LowpStage, JUST_RETURN_TAG, LOWP_N, NUM_LOWP_OPS};
#[cfg(target_arch = "x86_64")]
pub use pipeline::{run_pipeline_avx2, run_pipeline_avx512, run_plan_avx2, run_plan_avx512};
#[cfg(target_arch = "aarch64")]
pub use pipeline::{run_pipeline_neon, run_plan_neon};
pub use pipeline::{analyze_lowp_plan, run_chunk, run_pipeline, run_plan, LowpPlan, LowpRegs};
