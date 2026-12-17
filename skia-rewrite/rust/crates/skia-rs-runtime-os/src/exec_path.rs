//! Pure-Rust port of `src/utils/SkGetExecutablePath_linux.cpp`.
//!
//! Uses `std::env::current_exe()` (which reads `/proc/self/exe` on Linux) and
//! returns raw OS path bytes without requiring UTF-8 validity.

use std::env;
use std::path::Path;

/// Converts a `Path` into raw OS bytes without lossy UTF-8 replacement on Unix.
#[cfg(unix)]
pub fn path_to_os_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

/// Converts a `Path` into UTF-8 bytes on non-Unix platforms.
#[cfg(not(unix))]
pub fn path_to_os_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}

/// Returns the fully-qualified path to the currently-running executable as raw
/// OS bytes, or an empty `Vec<u8>` on failure.
pub fn executable_path() -> Vec<u8> {
    match env::current_exe() {
        Ok(path) => path_to_os_bytes(&path),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_executable_path_exists_and_is_non_empty() {
        let bytes = executable_path();
        assert!(!bytes.is_empty(), "current_exe() should succeed on Linux test runner");

        #[cfg(unix)]
        {
            use std::ffi::OsStr;
            use std::os::unix::ffi::OsStrExt;
            let p = Path::new(OsStr::from_bytes(&bytes));
            assert!(p.is_absolute(), "executable path should be absolute: {p:?}");
            assert!(p.exists(), "executable path should exist on disk: {p:?}");
        }
    }
}
