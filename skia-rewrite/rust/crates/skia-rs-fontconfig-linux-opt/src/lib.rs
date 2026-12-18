#![forbid(unsafe_code)]

//! Safe Rust implementation of optional Linux and Fuchsia Skia subsystems (`P6B.1`).
//!
//! Replaces logic from 12 optional upstream files:
//! - `src/ports/SkFontConfigInterface.cpp`
//! - `src/ports/SkFontConfigInterface_direct.cpp`
//! - `src/ports/SkFontConfigInterface_direct_factory.cpp`
//! - `src/ports/SkFontMgr_FontConfigInterface.cpp`
//! - `src/ports/SkFontMgr_fontconfig.cpp`
//! - `src/gpu/ganesh/gl/glx/GrGLMakeGLXInterface.cpp`
//! - `src/gpu/ganesh/gl/glx/GrGLMakeNativeInterface_glx.cpp`
//! - `src/gpu/ganesh/gl/GrGLMakeNativeInterface_none.cpp`
//! - `src/gpu/ganesh/gl/epoxy/GrGLMakeEpoxyEGLInterface.cpp`
//! - `src/ports/SkMemory_mozalloc.cpp`
//! - `modules/audioplayer/SkAudioPlayer_sfml.cpp`
//! - `src/ports/SkFontMgr_fuchsia.cpp`

pub mod audio_sfml;
pub mod fci;
pub mod fontconfig_mgr;
pub mod fontconfig_style;
pub mod fuchsia;
pub mod gl_opt;
pub mod mozalloc;
