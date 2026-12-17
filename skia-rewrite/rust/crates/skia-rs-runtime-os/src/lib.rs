#![forbid(unsafe_code)]

//! Safe Rust runtime OS layer (`P6A.3`) covering:
//! - `src/core/SkATrace.cpp`
//! - `src/core/SkDebug.cpp`
//! - `src/core/SkLog.cpp`
//! - `src/ports/SkLog_stdio.cpp`
//! - `src/ports/SkOSFile_posix.cpp`
//! - `src/ports/SkOSFile_stdio.cpp`
//! - `src/ports/SkGlobalInitialization_default.cpp`
//! - `src/utils/SkOSPath.cpp`
//! - `src/utils/SkGetExecutablePath_linux.cpp`
//! - `src/utils/SkEventTracer.cpp`
//! - `src/utils/SkLogHandler.cpp`

pub mod exec_path;
pub mod global_init;
pub mod logging;
pub mod os_file;
pub mod os_path;
pub mod trace;
