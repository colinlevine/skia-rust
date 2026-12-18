#![forbid(unsafe_code)]

//! Safe Rust core logic for Skia's optional and experimental backends (`P6B.2`).
//!
//! Covers six subsystems across 23 upstream C++ source files:
//! - [`vello`]: Graphite Vello compute step descriptors, resource bindings, and dispatch planning.
//! - [`sparse_strips`]: Graphite sparse-strip render steps, alpha-atlas paging, curve flattening,
//!   and tile-clip strip generation.
//! - [`sksl_opt`]: SkSL standalone module file loading, HLSL/SPIRV-Cross options, and SPIR-V /
//!   WGSL validator option & diagnostic formatting.
//! - [`codecs`]: Optional AVIF (CrabbyAvif) and JPEG XL (libjxl) codec metadata, origin/gainmap
//!   math, format selection, and row pixel conversion.
//! - [`fontations`]: Fontations typeface, scaler context hinting/metrics/bitmap-matrix, scanner,
//!   variation fusion, and COLR v1 paint/gradient math.
//! - [`unicode_opt`]: Optional SkUnicode backends (Bidi, Client, ICU4X, Runtime ICU loader,
//!   Libgrapheme, and ICU Bidi subset validation).

pub mod codecs;
pub mod fontations;
pub mod sksl_opt;
pub mod sparse_strips;
pub mod unicode_opt;
pub mod vello;
