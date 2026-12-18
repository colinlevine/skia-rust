//! Optional Ganesh GL interface factory logic in safe Rust:
//! - `GrGLMakeGLXInterface.cpp` / `GrGLMakeNativeInterface_glx.cpp`: EGL proc-name filtering
//! - `GrGLMakeEpoxyEGLInterface.cpp`: exact binary-searched table for `GR_GL_CORE_FUNCTIONS_EACH`
//! - `GrGLMakeNativeInterface_none.cpp`: null native interface policy

/// Returns `true` if `name` should be queried through `glXGetProcAddress`.
///
/// Matches `GrGLMakeGLXInterface.cpp`: avoids calling `glXGetProcAddress()` for `"egl*"` procs
/// because some drivers erroneously return non-null stubs for EGL symbols.
pub fn glx_should_query_proc(name: &str) -> bool {
    !name.is_empty() && !name.starts_with("egl")
}

/// Returns `true` if a current GLX context is available to assemble a GLX interface.
#[inline]
pub const fn glx_can_assemble(has_current_context: bool) -> bool {
    has_current_context
}

/// Returns `false` — the `none` GL native interface backend never supplies a native interface.
#[inline]
pub const fn gl_none_has_native_interface() -> bool {
    false
}

/// Exact list of all 107 core functions in `src/gpu/ganesh/gl/GrGLCoreFunctions.h`
/// (`GR_GL_CORE_FUNCTIONS_EACH(M)`), in identical declaration order (which is sorted in ASCII).
pub const EPOXY_CORE_FUNCTIONS: [&str; 107] = [
    "eglGetCurrentDisplay",
    "eglQueryString",
    "glActiveTexture",
    "glAttachShader",
    "glBindAttribLocation",
    "glBindBuffer",
    "glBindFramebuffer",
    "glBindRenderbuffer",
    "glBindTexture",
    "glBlendColor",
    "glBlendEquation",
    "glBlendFunc",
    "glBufferData",
    "glBufferSubData",
    "glCheckFramebufferStatus",
    "glClear",
    "glClearColor",
    "glClearStencil",
    "glColorMask",
    "glCompileShader",
    "glCompressedTexImage2D",
    "glCompressedTexSubImage2D",
    "glCopyTexSubImage2D",
    "glCreateProgram",
    "glCreateShader",
    "glCullFace",
    "glDeleteBuffers",
    "glDeleteFramebuffers",
    "glDeleteProgram",
    "glDeleteRenderbuffers",
    "glDeleteShader",
    "glDeleteTextures",
    "glDepthMask",
    "glDisable",
    "glDisableVertexAttribArray",
    "glDrawArrays",
    "glDrawElements",
    "glEnable",
    "glEnableVertexAttribArray",
    "glFinish",
    "glFlush",
    "glFramebufferRenderbuffer",
    "glFramebufferTexture2D",
    "glFrontFace",
    "glGenBuffers",
    "glGenFramebuffers",
    "glGenRenderbuffers",
    "glGenTextures",
    "glGenerateMipmap",
    "glGetBufferParameteriv",
    "glGetError",
    "glGetFramebufferAttachmentParameteriv",
    "glGetIntegerv",
    "glGetProgramInfoLog",
    "glGetProgramiv",
    "glGetRenderbufferParameteriv",
    "glGetShaderInfoLog",
    "glGetShaderPrecisionFormat",
    "glGetShaderiv",
    "glGetString",
    "glGetUniformLocation",
    "glIsTexture",
    "glLineWidth",
    "glLinkProgram",
    "glPixelStorei",
    "glReadPixels",
    "glRenderbufferStorage",
    "glScissor",
    "glShaderSource",
    "glStencilFunc",
    "glStencilFuncSeparate",
    "glStencilMask",
    "glStencilMaskSeparate",
    "glStencilOp",
    "glStencilOpSeparate",
    "glTexImage2D",
    "glTexParameterf",
    "glTexParameterfv",
    "glTexParameteri",
    "glTexParameteriv",
    "glTexSubImage2D",
    "glUniform1f",
    "glUniform1fv",
    "glUniform1i",
    "glUniform1iv",
    "glUniform2f",
    "glUniform2fv",
    "glUniform2i",
    "glUniform2iv",
    "glUniform3f",
    "glUniform3fv",
    "glUniform3i",
    "glUniform3iv",
    "glUniform4f",
    "glUniform4fv",
    "glUniform4i",
    "glUniform4iv",
    "glUniformMatrix2fv",
    "glUniformMatrix3fv",
    "glUniformMatrix4fv",
    "glUseProgram",
    "glVertexAttrib1f",
    "glVertexAttrib2fv",
    "glVertexAttrib3fv",
    "glVertexAttrib4fv",
    "glVertexAttribPointer",
    "glViewport",
];

/// Looks up `name` in `EPOXY_CORE_FUNCTIONS` via binary search, returning its exact index
/// into the `GR_GL_CORE_FUNCTIONS_EACH` dispatch table or `None` to fall back to
/// `epoxy_eglGetProcAddress`.
pub fn epoxy_core_function_index(name: &str) -> Option<usize> {
    EPOXY_CORE_FUNCTIONS.binary_search(&name).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glx_proc_filter_blocks_egl_prefix() {
        assert!(!glx_should_query_proc("eglGetProcAddress"));
        assert!(!glx_should_query_proc("egl"));
        assert!(!glx_should_query_proc(""));
        assert!(glx_should_query_proc("glClear"));
        assert!(glx_should_query_proc("glXSwapBuffers"));
        assert!(glx_should_query_proc("EGL_case_sensitive"));
        assert!(glx_can_assemble(true));
        assert!(!glx_can_assemble(false));
        assert!(!gl_none_has_native_interface());
    }

    #[test]
    fn epoxy_core_table_is_strictly_sorted_and_searchable() {
        for pair in EPOXY_CORE_FUNCTIONS.windows(2) {
            assert!(
                pair[0] < pair[1],
                "EPOXY_CORE_FUNCTIONS out of order: {} >= {}",
                pair[0],
                pair[1]
            );
        }
        for (i, &name) in EPOXY_CORE_FUNCTIONS.iter().enumerate() {
            assert_eq!(epoxy_core_function_index(name), Some(i));
        }
        assert_eq!(epoxy_core_function_index("glBindVertexArray"), None);
        assert_eq!(epoxy_core_function_index(""), None);
    }
}
