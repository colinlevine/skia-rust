#![forbid(unsafe_code)]

//! Safe Rust port of Skia `src/utils` core utilities (`skia-rs-utils`):
//! - `camera`: `SkCamera.cpp` (`Patch3D`, `Camera3D`, `View3D`)
//! - `json_writer`: `SkJSONWriter.cpp` / `SkJSONWriter.h`
//! - `parse`: `SkParse.cpp`
//! - `parse_color`: `SkParseColor.cpp`
//! - `patch_utils`: `SkPatchUtils.cpp`
//! - `poly_utils`: `SkPolyUtils.cpp`
//! - `shader_utils`: `SkShaderUtils.cpp`

pub mod camera;
pub mod json_writer;
pub mod parse;
pub mod parse_color;
pub mod patch_utils;
pub mod poly_utils;
pub mod shader_utils;
