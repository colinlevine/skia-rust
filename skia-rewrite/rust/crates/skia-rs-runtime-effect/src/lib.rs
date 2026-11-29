#![forbid(unsafe_code)]

//! Safe Rust implementation of Phase 3 Module P3.12 (`SkRuntimeEffect`,
//! `SkKnownRuntimeEffects`, `SkRuntimeBlender`, `SkRuntimeShader`,
//! `SkRuntimeColorFilter`, and `SkRuntimeImageFilter`).

pub mod effect;
pub mod effects_impl;
pub mod known_effects;
pub mod types;
