//! WebGL GLES2/GLES3 proc-table routing, version parsing, and extension
//! classification (`src/gpu/ganesh/gl/webgl/GrGLMakeNativeInterface_webgl.cpp`).

/// Proc index returned by `resolve_webgl_native_proc`.
///
/// Mirrors `webgl_get_gl_proc` in `GrGLMakeNativeInterface_webgl.cpp`: Emscripten
/// provides all WebGL function pointers directly at link time; only `glGetString`
/// is dynamically routed through the proc getter callback to minimize code size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum WebGlNativeProc {
    Unsupported = -1,
    GlGetString = 0,
}

/// Resolves a GL proc name for `GrGLMakeAssembledWebGLInterface`'s `get` callback.
pub fn resolve_webgl_native_proc(name: &str) -> WebGlNativeProc {
    match name {
        "glGetString" => WebGlNativeProc::GlGetString,
        _ => WebGlNativeProc::Unsupported,
    }
}

/// WebGL specification major version inferred from `GL_VERSION` string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum WebGlVersion {
    Unknown = 0,
    WebGl1 = 1,
    WebGl2 = 2,
}

/// Classifies a `GL_VERSION` string reported by Emscripten / browser WebGL contexts.
///
/// Examples:
/// - `"OpenGL ES 2.0 (WebGL 1.0 ...)"` -> `WebGl1`
/// - `"OpenGL ES 3.0 (WebGL 2.0 ...)"` -> `WebGl2`
/// - `"WebGL 2.0"` -> `WebGl2`
pub fn parse_webgl_version(version_str: &str) -> WebGlVersion {
    if version_str.contains("WebGL 2.") || version_str.contains("OpenGL ES 3.") {
        WebGlVersion::WebGl2
    } else if version_str.contains("WebGL 1.") || version_str.contains("OpenGL ES 2.") {
        WebGlVersion::WebGl1
    } else {
        WebGlVersion::Unknown
    }
}

/// Standard WebGL extension capability flags relevant to Skia Ganesh WebGL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebGlExtensions {
    pub oes_standard_derivatives: bool,
    pub oes_vertex_array_object: bool,
    pub oes_texture_float: bool,
    pub oes_texture_half_float: bool,
    pub ext_color_buffer_float: bool,
    pub ext_color_buffer_half_float: bool,
    pub ext_disjoint_timer_query: bool,
    pub webgl_draw_buffers: bool,
    pub angle_instanced_arrays: bool,
    pub ext_srgb: bool,
    pub oes_element_index_uint: bool,
}

/// Parses a space-separated `GL_EXTENSIONS` string into `WebGlExtensions`.
pub fn parse_webgl_extensions(extensions_str: &str) -> WebGlExtensions {
    let mut ext = WebGlExtensions::default();
    for token in extensions_str.split_ascii_whitespace() {
        match token {
            "GL_OES_standard_derivatives" | "OES_standard_derivatives" => {
                ext.oes_standard_derivatives = true;
            }
            "GL_OES_vertex_array_object" | "OES_vertex_array_object" => {
                ext.oes_vertex_array_object = true;
            }
            "GL_OES_texture_float" | "OES_texture_float" => {
                ext.oes_texture_float = true;
            }
            "GL_OES_texture_half_float" | "OES_texture_half_float" => {
                ext.oes_texture_half_float = true;
            }
            "GL_EXT_color_buffer_float" | "EXT_color_buffer_float" => {
                ext.ext_color_buffer_float = true;
            }
            "GL_EXT_color_buffer_half_float" | "EXT_color_buffer_half_float" => {
                ext.ext_color_buffer_half_float = true;
            }
            "GL_EXT_disjoint_timer_query"
            | "EXT_disjoint_timer_query"
            | "GL_EXT_disjoint_timer_query_webgl2"
            | "EXT_disjoint_timer_query_webgl2" => {
                ext.ext_disjoint_timer_query = true;
            }
            "GL_WEBGL_draw_buffers" | "WEBGL_draw_buffers" | "GL_EXT_draw_buffers" => {
                ext.webgl_draw_buffers = true;
            }
            "GL_ANGLE_instanced_arrays" | "ANGLE_instanced_arrays" => {
                ext.angle_instanced_arrays = true;
            }
            "GL_EXT_sRGB" | "EXT_sRGB" => {
                ext.ext_srgb = true;
            }
            "GL_OES_element_index_uint" | "OES_element_index_uint" => {
                ext.oes_element_index_uint = true;
            }
            _ => {}
        }
    }
    ext
}

/// Returns true iff `proc_name` is a core GLES2/GLES3 function available statically
/// in Emscripten's WebGL headers (`<GLES3/gl32.h>`).
pub fn is_known_webgl_core_proc(proc_name: &str) -> bool {
    matches!(
        proc_name,
        "glActiveTexture"
            | "glAttachShader"
            | "glBindAttribLocation"
            | "glBindBuffer"
            | "glBindFramebuffer"
            | "glBindRenderbuffer"
            | "glBindTexture"
            | "glBindVertexArray"
            | "glBlendColor"
            | "glBlendEquation"
            | "glBlendFunc"
            | "glBlitFramebuffer"
            | "glBufferData"
            | "glBufferSubData"
            | "glCheckFramebufferStatus"
            | "glClear"
            | "glClearColor"
            | "glClearStencil"
            | "glColorMask"
            | "glCompileShader"
            | "glCompressedTexImage2D"
            | "glCompressedTexSubImage2D"
            | "glCopyTexSubImage2D"
            | "glCreateProgram"
            | "glCreateShader"
            | "glCullFace"
            | "glDeleteBuffers"
            | "glDeleteFramebuffers"
            | "glDeleteProgram"
            | "glDeleteRenderbuffers"
            | "glDeleteShader"
            | "glDeleteTextures"
            | "glDeleteVertexArrays"
            | "glDepthMask"
            | "glDisable"
            | "glDisableVertexAttribArray"
            | "glDrawArrays"
            | "glDrawArraysInstanced"
            | "glDrawBuffers"
            | "glDrawElements"
            | "glDrawElementsInstanced"
            | "glEnable"
            | "glEnableVertexAttribArray"
            | "glFinish"
            | "glFlush"
            | "glFramebufferRenderbuffer"
            | "glFramebufferTexture2D"
            | "glFrontFace"
            | "glGenBuffers"
            | "glGenFramebuffers"
            | "glGenRenderbuffers"
            | "glGenTextures"
            | "glGenVertexArrays"
            | "glGenerateMipmap"
            | "glGetError"
            | "glGetFloatv"
            | "glGetIntegerv"
            | "glGetProgramInfoLog"
            | "glGetProgramiv"
            | "glGetShaderInfoLog"
            | "glGetShaderPrecisionFormat"
            | "glGetShaderiv"
            | "glGetString"
            | "glGetStringi"
            | "glGetUniformLocation"
            | "glInvalidateFramebuffer"
            | "glLineWidth"
            | "glLinkProgram"
            | "glPixelStorei"
            | "glReadBuffer"
            | "glReadPixels"
            | "glRenderbufferStorage"
            | "glRenderbufferStorageMultisample"
            | "glScissor"
            | "glShaderSource"
            | "glStencilFunc"
            | "glStencilFuncSeparate"
            | "glStencilMask"
            | "glStencilMaskSeparate"
            | "glStencilOp"
            | "glStencilOpSeparate"
            | "glTexImage2D"
            | "glTexParameterf"
            | "glTexParameteri"
            | "glTexStorage2D"
            | "glTexSubImage2D"
            | "glUniform1f"
            | "glUniform1fv"
            | "glUniform1i"
            | "glUniform1iv"
            | "glUniform2f"
            | "glUniform2fv"
            | "glUniform3f"
            | "glUniform3fv"
            | "glUniform4f"
            | "glUniform4fv"
            | "glUniformMatrix2fv"
            | "glUniformMatrix3fv"
            | "glUniformMatrix4fv"
            | "glUseProgram"
            | "glVertexAttrib1f"
            | "glVertexAttrib2fv"
            | "glVertexAttrib3fv"
            | "glVertexAttrib4fv"
            | "glVertexAttribDivisor"
            | "glVertexAttribIPointer"
            | "glVertexAttribPointer"
            | "glViewport"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webgl_proc_routing() {
        assert_eq!(
            resolve_webgl_native_proc("glGetString"),
            WebGlNativeProc::GlGetString
        );
        assert_eq!(
            resolve_webgl_native_proc("glBindTexture"),
            WebGlNativeProc::Unsupported
        );
        assert!(is_known_webgl_core_proc("glGetString"));
        assert!(is_known_webgl_core_proc("glBlitFramebuffer"));
        assert!(!is_known_webgl_core_proc("glNotARealProc"));
    }

    #[test]
    fn webgl_version_and_extension_parsing() {
        assert_eq!(
            parse_webgl_version("OpenGL ES 3.0 (WebGL 2.0 (OpenGL ES 3.0 Chromium))"),
            WebGlVersion::WebGl2
        );
        assert_eq!(
            parse_webgl_version("OpenGL ES 2.0 (WebGL 1.0)"),
            WebGlVersion::WebGl1
        );
        assert_eq!(parse_webgl_version("OpenGL 4.6"), WebGlVersion::Unknown);

        let ext = parse_webgl_extensions(
            "GL_OES_standard_derivatives EXT_color_buffer_float GL_EXT_sRGB OES_vertex_array_object",
        );
        assert!(ext.oes_standard_derivatives);
        assert!(ext.ext_color_buffer_float);
        assert!(ext.ext_srgb);
        assert!(ext.oes_vertex_array_object);
        assert!(!ext.webgl_draw_buffers);
    }
}
