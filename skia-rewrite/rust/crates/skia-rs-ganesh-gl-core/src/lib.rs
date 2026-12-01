#![forbid(unsafe_code)]

//! Safe Rust implementation of Phase 4A Module P4.16 (`skia-rs-ganesh-gl-core`),
//! covering all 15 Ganesh OpenGL/EGL Core, Caps, Extensions, Context, GL Interface
//! Assembly, and EGL Interface C++ files in `src/gpu/ganesh/gl/`:
//!
//! - `GrGLUtil.cpp`, `GrGLGLSL.cpp`, `GrGLTypesPriv.cpp` -> [`util`]
//! - `GrGLExtensions.cpp` -> [`extensions`]
//! - `GrGLBackendSurface.cpp` -> [`backend_surface`]
//! - `GrGLAssembleHelpers.cpp`, `GrGLAssembleInterface.cpp`,
//!   `GrGLAssembleGLInterfaceAutogen.cpp`, `GrGLAssembleGLESInterfaceAutogen.cpp`,
//!   `GrGLAssembleWebGLInterfaceAutogen.cpp`, `GrGLInterfaceAutogen.cpp`,
//!   `egl/GrGLMakeEGLInterface.cpp`, `egl/GrGLMakeNativeInterface_egl.cpp` -> [`interface`]
//! - `GrGLContext.cpp` -> [`context`]
//! - `GrGLCaps.cpp` -> [`caps`]

pub mod backend_surface;
pub mod caps;
pub mod caps_formats;
pub mod context;
pub mod extensions;
pub mod gl_constants;
pub mod interface;
pub mod util;
