//! Windows OpenGL (WGL) interface selection, version string classification,
//! extension parsing, and symbol pointer filtering.
//!
//! Ports logic from:
//! - `src/gpu/ganesh/gl/win/GrGLMakeNativeInterface_win.cpp`
//! - `src/gpu/ganesh/gl/win/GrGLMakeWinInterface.cpp`

/// OpenGL standard classification matching `GrGLStandard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum WglGlStandard {
    None = 0,
    Gl = 1,
    Gles = 2,
}

/// Returns `true` if Windows native WGL interface is supported on this CPU architecture.
///
/// Mirrors `#if defined(_M_ARM64)` in `GrGLMakeNativeInterface_win.cpp` (ARM64 returns nullptr).
pub fn is_win_native_gl_supported(is_arm64: bool) -> bool {
    !is_arm64
}

/// Classifies the GL standard from a `glGetString(GL_VERSION)` string.
///
/// Mirrors `GrGLGetStandardInUseFromString`:
/// - `"OpenGL ES ..."` / `"OpenGL ES-CM ..."` / `"OpenGL ES-CL ..."` -> `Gles`
/// - Desktop GL strings starting with a digit (`"4.6 ..."`) -> `Gl`
/// - Empty or unrecognized strings -> `None`.
pub fn classify_gl_version_string(version: &str) -> WglGlStandard {
    if version.is_empty() {
        return WglGlStandard::None;
    }
    if version.starts_with("OpenGL ES ")
        || version.starts_with("OpenGL ES-CM ")
        || version.starts_with("OpenGL ES-CL ")
    {
        return WglGlStandard::Gles;
    }
    let first = version.as_bytes()[0];
    if first.is_ascii_digit() {
        WglGlStandard::Gl
    } else {
        WglGlStandard::None
    }
}

/// Validates a function pointer returned by `wglGetProcAddress`.
///
/// Per MSDN, `wglGetProcAddress` may return `0`, `1`, `2`, `3`, or `(void*)-1` on failure.
pub fn is_valid_wgl_proc_addr(addr: usize) -> bool {
    !matches!(addr, 0 | 1 | 2 | 3 | usize::MAX)
}

/// Validates that a requested GL/WGL symbol name is a non-empty ASCII identifier.
pub fn is_valid_gl_symbol_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Checks whether a space-delimited WGL extension string contains `ext_name`.
pub fn has_wgl_extension(extensions: &str, ext_name: &str) -> bool {
    if ext_name.is_empty() {
        return false;
    }
    extensions.split_ascii_whitespace().any(|tok| tok == ext_name)
}

/// Collects all unique WGL extension names from a space-delimited extension string.
pub fn parse_wgl_extensions(extensions: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for tok in extensions.split_ascii_whitespace() {
        if !out.contains(&tok) {
            out.push(tok);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gl_version_classification() {
        assert_eq!(classify_gl_version_string("4.6.0 NVIDIA 536.23"), WglGlStandard::Gl);
        assert_eq!(classify_gl_version_string("OpenGL ES 3.2 ANGLE"), WglGlStandard::Gles);
        assert_eq!(classify_gl_version_string("OpenGL ES-CM 1.1"), WglGlStandard::Gles);
        assert_eq!(classify_gl_version_string("OpenGL ES-CL 1.0"), WglGlStandard::Gles);
        assert_eq!(classify_gl_version_string(""), WglGlStandard::None);
        assert_eq!(classify_gl_version_string("WebGL 2.0"), WglGlStandard::None);
    }

    #[test]
    fn proc_addr_and_extensions() {
        assert!(!is_valid_wgl_proc_addr(0));
        assert!(!is_valid_wgl_proc_addr(1));
        assert!(!is_valid_wgl_proc_addr(2));
        assert!(!is_valid_wgl_proc_addr(3));
        assert!(!is_valid_wgl_proc_addr(usize::MAX));
        assert!(is_valid_wgl_proc_addr(0x7ff8_1234_5678usize & usize::MAX));

        assert!(is_valid_gl_symbol_name("glGetString"));
        assert!(!is_valid_gl_symbol_name(""));
        assert!(!is_valid_gl_symbol_name("gl Get"));

        let exts = "WGL_ARB_create_context WGL_EXT_swap_control WGL_ARB_pixel_format";
        assert!(has_wgl_extension(exts, "WGL_EXT_swap_control"));
        assert!(!has_wgl_extension(exts, "WGL_EXT_swap"));
        assert_eq!(parse_wgl_extensions(exts).len(), 3);
        assert!(is_win_native_gl_supported(false));
        assert!(!is_win_native_gl_supported(true));
    }
}
