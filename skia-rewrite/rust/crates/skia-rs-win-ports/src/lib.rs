#![forbid(unsafe_code)]
//! Pure safe Rust implementation of Windows OS, COM, WIC, GDI, DirectWrite, and WGL
//! logic for Skia's Windows ports (`P6B.3`).
//!
//! Covers all non-OS-syscall logic from:
//! - `src/ports/SkOSFile_win.cpp`
//! - `src/ports/SkLog_win.cpp`
//! - `src/utils/SkGetExecutablePath_win.cpp`
//! - `src/ports/SkImageGeneratorWIC.cpp`
//! - `src/utils/win/SkAutoCoInitialize.cpp`
//! - `src/utils/win/SkDWrite.cpp`
//! - `src/utils/win/SkDWriteFontFileStream.cpp`
//! - `src/utils/win/SkDWriteGeometrySink.cpp`
//! - `src/utils/win/SkHRESULT.cpp`
//! - `src/utils/win/SkIStream.cpp`
//! - `src/ports/SkFontHost_win.cpp`
//! - `src/ports/SkFontMgr_win_dw.cpp`
//! - `src/ports/SkScalerContext_win_dw.cpp`
//! - `src/ports/SkTypeface_win_dw.cpp`
//! - `src/gpu/ganesh/gl/win/GrGLMakeNativeInterface_win.cpp`
//! - `src/gpu/ganesh/gl/win/GrGLMakeWinInterface.cpp`

pub mod com;
pub mod dwrite;
pub mod dwrite_scaler;
pub mod gdi_font;
pub mod os_file;
pub mod utf;
pub mod wgl;
pub mod wic;
