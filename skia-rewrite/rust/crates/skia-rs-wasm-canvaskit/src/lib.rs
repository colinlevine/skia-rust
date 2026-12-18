#![forbid(unsafe_code)]

//! Pure safe Rust business logic for WASM / CanvasKit & WebGL (`P6B.8`).
//!
//! Replaces the business logic across the 13 CanvasKit / WebGL C++ translation units:
//! - `modules/canvaskit/canvaskit_bindings.cpp`
//! - `modules/canvaskit/bidi_bindings.cpp`
//! - `modules/canvaskit/bidi_bindings_gen.cpp`
//! - `modules/canvaskit/bidi_c_api.cpp`
//! - `modules/canvaskit/paragraph_bindings.cpp`
//! - `modules/canvaskit/paragraph_bindings_gen.cpp`
//! - `modules/canvaskit/skottie_bindings.cpp`
//! - `modules/canvaskit/debugger_bindings.cpp`
//! - `modules/canvaskit/gm_bindings.cpp`
//! - `modules/canvaskit/viewer_bindings.cpp`
//! - `modules/canvaskit/wasm_tools/SIMD/simd_float_capabilities.cpp`
//! - `modules/canvaskit/wasm_tools/SIMD/simd_int_capabilities.cpp`
//! - `src/gpu/ganesh/gl/webgl/GrGLMakeNativeInterface_webgl.cpp`

pub mod bidi;
pub mod color_matrix;
pub mod paragraph;
pub mod path_cmds;
pub mod runtime_effect;
pub mod skottie;
pub mod tools;
pub mod webgl;
