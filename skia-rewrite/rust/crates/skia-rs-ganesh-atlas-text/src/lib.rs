#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.11 (`skia-rs-ganesh-atlas-text`), covering all 8 active
//! Ganesh atlas, software mask helper, and GPU text C++ source files:
//!
//! - `src/gpu/ganesh/GrAtlasTypes.cpp`        -> [`atlas_types`]
//! - `src/gpu/ganesh/GrDrawOpAtlas.cpp`       -> [`draw_op_atlas`]
//! - `src/gpu/ganesh/GrDynamicAtlas.cpp`      -> [`dynamic_atlas`]
//! - `src/gpu/ganesh/GrSWMaskHelper.cpp`      -> [`sw_mask_helper`]
//! - `src/gpu/ganesh/ops/AtlasTextOp.cpp`     -> [`atlas_text_op`]
//! - `src/gpu/ganesh/text/GlyphData.cpp`      -> [`glyph_data`]
//! - `src/gpu/ganesh/text/GrAtlasManager.cpp` -> [`atlas_manager`]
//! - `src/gpu/ganesh/text/TextStrike.cpp`     -> [`text_strike`]

pub mod atlas_manager;
pub mod atlas_text_op;
pub mod atlas_types;
pub mod draw_op_atlas;
pub mod dynamic_atlas;
pub mod glyph_data;
pub mod sw_mask_helper;
pub mod text_strike;
