//! Safe Rust implementation of Phase 3 Module P3.6 (`skia-rs-sksl-transform`).
//!
//! Covers all 16 SkSL IR transform passes (`src/sksl/transform/*.cpp`) and all 3 SkSL
//! debug tracing files (`src/sksl/tracing/*.cpp`: `SkSLDebugTracePriv`, `SkSLDebugTracePlayer`,
//! and `SkSLTraceHook`).

#![forbid(unsafe_code)]

pub mod debug_trace;
pub mod trace_player;
pub mod transform;
pub mod types;
