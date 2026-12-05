#![forbid(unsafe_code)]

//! Safe Rust port of Skia's `modules/bentleyottmann` module (Phase 5.2).
//!
//! Includes:
//! - Exact 96-bit signed integer arithmetic (`int96`)
//! - Exact integer points & segments (`point`, `segment`)
//! - Path-to-integer contour conversion (`contour`)
//! - Bentley-Ottmann sweep-line event queue & status line (`event_queue`, `sweep_line`)
//! - `bentley_ottmann_1` and `brute_force_crossings` (`bentley_ottmann1`, `brute_force`)
//! - Myers plane-sweep segment intersection algorithm (`myers`)

pub mod bentley_ottmann1;
pub mod brute_force;
pub mod contour;
pub mod event_queue;
pub mod int96;
pub mod myers;
pub mod point;
pub mod segment;
pub mod sweep_line;
