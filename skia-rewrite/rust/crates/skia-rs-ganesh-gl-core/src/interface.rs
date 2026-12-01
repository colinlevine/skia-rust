//! Safe Rust port of:
//! - `src/gpu/ganesh/gl/GrGLAssembleHelpers.cpp`
//! - `src/gpu/ganesh/gl/GrGLAssembleInterface.cpp`
//! - `src/gpu/ganesh/gl/GrGLAssembleGLInterfaceAutogen.cpp`
//! - `src/gpu/ganesh/gl/GrGLAssembleGLESInterfaceAutogen.cpp`
//! - `src/gpu/ganesh/gl/GrGLAssembleWebGLInterfaceAutogen.cpp`
//! - `src/gpu/ganesh/gl/GrGLInterfaceAutogen.cpp`
//! - `src/gpu/ganesh/gl/egl/GrGLMakeEGLInterface.cpp`
//! - `src/gpu/ganesh/gl/egl/GrGLMakeNativeInterface_egl.cpp`

use crate::gl_constants::{
    gl_ver, GrGLStandard, GrGLVersion, GR_GL_CONTEXT_LOST, GR_GL_INVALID_ENUM,
    GR_GL_INVALID_OPERATION, GR_GL_INVALID_VALUE, GR_GL_INVALID_VER, GR_GL_NO_ERROR,
    GR_GL_OUT_OF_MEMORY,
};
use crate::util::gl_get_standard_in_use_from_string;

/// Total number of function pointer slots in `GrGLInterface::Functions`.
pub const GL_FUNC_COUNT: usize = 205;

/// Canonical IDs matching the exact field order in `GrGLInterface::Functions`.
#[repr(u16)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GlFuncId {
    ActiveTexture = 0,
    AttachShader = 1,
    BeginQuery = 2,
    BindAttribLocation = 3,
    BindBuffer = 4,
    BindFragDataLocation = 5,
    BindFragDataLocationIndexed = 6,
    BindFramebuffer = 7,
    BindRenderbuffer = 8,
    BindSampler = 9,
    BindTexture = 10,
    BindVertexArray = 11,
    BlendBarrier = 12,
    BlendColor = 13,
    BlendEquation = 14,
    BlendFunc = 15,
    BlitFramebuffer = 16,
    BufferData = 17,
    BufferSubData = 18,
    CheckFramebufferStatus = 19,
    Clear = 20,
    ClearColor = 21,
    ClearStencil = 22,
    ClearTexImage = 23,
    ClearTexSubImage = 24,
    ColorMask = 25,
    CompileShader = 26,
    CompressedTexImage2D = 27,
    CompressedTexSubImage2D = 28,
    CopyBufferSubData = 29,
    CopyTexSubImage2D = 30,
    CreateProgram = 31,
    CreateShader = 32,
    CullFace = 33,
    DeleteBuffers = 34,
    DeleteFences = 35,
    DeleteFramebuffers = 36,
    DeleteProgram = 37,
    DeleteQueries = 38,
    DeleteRenderbuffers = 39,
    DeleteSamplers = 40,
    DeleteShader = 41,
    DeleteTextures = 42,
    DeleteVertexArrays = 43,
    DepthMask = 44,
    Disable = 45,
    DisableVertexAttribArray = 46,
    DrawArrays = 47,
    DrawArraysIndirect = 48,
    DrawArraysInstanced = 49,
    DrawBuffer = 50,
    DrawBuffers = 51,
    DrawElements = 52,
    DrawElementsIndirect = 53,
    DrawElementsInstanced = 54,
    DrawRangeElements = 55,
    Enable = 56,
    EnableVertexAttribArray = 57,
    EndQuery = 58,
    Finish = 59,
    FinishFence = 60,
    Flush = 61,
    FlushMappedBufferRange = 62,
    FramebufferRenderbuffer = 63,
    FramebufferTexture2D = 64,
    FramebufferTexture2DMultisample = 65,
    FrontFace = 66,
    GenBuffers = 67,
    GenFences = 68,
    GenFramebuffers = 69,
    GenerateMipmap = 70,
    GenQueries = 71,
    GenRenderbuffers = 72,
    GenSamplers = 73,
    GenTextures = 74,
    GenVertexArrays = 75,
    GetBufferParameteriv = 76,
    GetError = 77,
    GetFramebufferAttachmentParameteriv = 78,
    GetFloatv = 79,
    GetIntegerv = 80,
    GetMultisamplefv = 81,
    GetProgramBinary = 82,
    GetProgramInfoLog = 83,
    GetProgramiv = 84,
    GetQueryObjecti64v = 85,
    GetQueryObjectui64v = 86,
    GetQueryObjectuiv = 87,
    GetQueryiv = 88,
    GetRenderbufferParameteriv = 89,
    GetShaderInfoLog = 90,
    GetShaderiv = 91,
    GetShaderPrecisionFormat = 92,
    GetString = 93,
    GetStringi = 94,
    GetTexLevelParameteriv = 95,
    GetUniformLocation = 96,
    InsertEventMarker = 97,
    InvalidateBufferData = 98,
    InvalidateBufferSubData = 99,
    InvalidateFramebuffer = 100,
    InvalidateSubFramebuffer = 101,
    InvalidateTexImage = 102,
    InvalidateTexSubImage = 103,
    IsTexture = 104,
    LineWidth = 105,
    LinkProgram = 106,
    ProgramBinary = 107,
    ProgramParameteri = 108,
    MapBuffer = 109,
    MapBufferRange = 110,
    MapBufferSubData = 111,
    MapTexSubImage2D = 112,
    MemoryBarrier = 113,
    DrawArraysInstancedBaseInstance = 114,
    DrawElementsInstancedBaseVertexBaseInstance = 115,
    MultiDrawArraysIndirect = 116,
    MultiDrawElementsIndirect = 117,
    MultiDrawArraysInstancedBaseInstance = 118,
    MultiDrawElementsInstancedBaseVertexBaseInstance = 119,
    PatchParameteri = 120,
    PixelStorei = 121,
    PolygonMode = 122,
    PopGroupMarker = 123,
    PushGroupMarker = 124,
    QueryCounter = 125,
    ReadBuffer = 126,
    ReadPixels = 127,
    RenderbufferStorage = 128,
    RenderbufferStorageMultisampleES2EXT = 129,
    RenderbufferStorageMultisampleES2APPLE = 130,
    RenderbufferStorageMultisample = 131,
    BindUniformLocation = 132,
    ResolveMultisampleFramebuffer = 133,
    SamplerParameterf = 134,
    SamplerParameteri = 135,
    SamplerParameteriv = 136,
    Scissor = 137,
    SetFence = 138,
    ShaderSource = 139,
    StencilFunc = 140,
    StencilFuncSeparate = 141,
    StencilMask = 142,
    StencilMaskSeparate = 143,
    StencilOp = 144,
    StencilOpSeparate = 145,
    TestFence = 146,
    TexBuffer = 147,
    TexBufferRange = 148,
    TexImage2D = 149,
    TexParameterf = 150,
    TexParameterfv = 151,
    TexParameteri = 152,
    TexParameteriv = 153,
    TexSubImage2D = 154,
    TexStorage2D = 155,
    TextureBarrier = 156,
    DiscardFramebuffer = 157,
    Uniform1f = 158,
    Uniform1i = 159,
    Uniform1fv = 160,
    Uniform1iv = 161,
    Uniform2f = 162,
    Uniform2i = 163,
    Uniform2fv = 164,
    Uniform2iv = 165,
    Uniform3f = 166,
    Uniform3i = 167,
    Uniform3fv = 168,
    Uniform3iv = 169,
    Uniform4f = 170,
    Uniform4i = 171,
    Uniform4fv = 172,
    Uniform4iv = 173,
    UniformMatrix2fv = 174,
    UniformMatrix3fv = 175,
    UniformMatrix4fv = 176,
    UnmapBuffer = 177,
    UnmapBufferSubData = 178,
    UnmapTexSubImage2D = 179,
    UseProgram = 180,
    VertexAttrib1f = 181,
    VertexAttrib2fv = 182,
    VertexAttrib3fv = 183,
    VertexAttrib4fv = 184,
    VertexAttribDivisor = 185,
    VertexAttribIPointer = 186,
    VertexAttribPointer = 187,
    Viewport = 188,
    FenceSync = 189,
    IsSync = 190,
    ClientWaitSync = 191,
    WaitSync = 192,
    DeleteSync = 193,
    GetInternalformativ = 194,
    DebugMessageControl = 195,
    DebugMessageInsert = 196,
    DebugMessageCallback = 197,
    GetDebugMessageLog = 198,
    PushDebugGroup = 199,
    PopDebugGroup = 200,
    ObjectLabel = 201,
    WindowRectangles = 202,
    StartTiling = 203,
    EndTiling = 204,
}

/// One step in a GL interface assembly plan: resolve `proc_name` via `get(ctx, proc_name)`
/// and assign it into `GrGLInterface::Functions` slot `func_id`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AssemblyStep {
    pub func_id: GlFuncId,
    /// NUL-terminated ASCII C string for zero-copy FFI.
    pub proc_name_nul: &'static [u8],
}

impl AssemblyStep {
    #[inline]
    pub const fn new(func_id: GlFuncId, proc_name_nul: &'static [u8]) -> Self {
        Self {
            func_id,
            proc_name_nul,
        }
    }

    #[inline]
    pub fn proc_name(&self) -> &'static str {
        let len = self.proc_name_nul.len().saturating_sub(1);
        core::str::from_utf8(&self.proc_name_nul[..len]).unwrap_or("")
    }
}

/// Helper to push a core base set of 91 functions shared by GL, GLES, and WebGL.
fn push_common_base_functions(out: &mut Vec<AssemblyStep>) {
    use GlFuncId::*;
    const BASE: &[AssemblyStep] = &[
        AssemblyStep::new(ActiveTexture, b"glActiveTexture\0"),
        AssemblyStep::new(AttachShader, b"glAttachShader\0"),
        AssemblyStep::new(BindAttribLocation, b"glBindAttribLocation\0"),
        AssemblyStep::new(BindBuffer, b"glBindBuffer\0"),
        AssemblyStep::new(BindTexture, b"glBindTexture\0"),
        AssemblyStep::new(BlendColor, b"glBlendColor\0"),
        AssemblyStep::new(BlendEquation, b"glBlendEquation\0"),
        AssemblyStep::new(BlendFunc, b"glBlendFunc\0"),
        AssemblyStep::new(BufferData, b"glBufferData\0"),
        AssemblyStep::new(BufferSubData, b"glBufferSubData\0"),
        AssemblyStep::new(Clear, b"glClear\0"),
        AssemblyStep::new(ClearColor, b"glClearColor\0"),
        AssemblyStep::new(ClearStencil, b"glClearStencil\0"),
        AssemblyStep::new(ColorMask, b"glColorMask\0"),
        AssemblyStep::new(CompileShader, b"glCompileShader\0"),
        AssemblyStep::new(CompressedTexImage2D, b"glCompressedTexImage2D\0"),
        AssemblyStep::new(CompressedTexSubImage2D, b"glCompressedTexSubImage2D\0"),
        AssemblyStep::new(CopyTexSubImage2D, b"glCopyTexSubImage2D\0"),
        AssemblyStep::new(CreateProgram, b"glCreateProgram\0"),
        AssemblyStep::new(CreateShader, b"glCreateShader\0"),
        AssemblyStep::new(CullFace, b"glCullFace\0"),
        AssemblyStep::new(DeleteBuffers, b"glDeleteBuffers\0"),
        AssemblyStep::new(DeleteProgram, b"glDeleteProgram\0"),
        AssemblyStep::new(DeleteShader, b"glDeleteShader\0"),
        AssemblyStep::new(DeleteTextures, b"glDeleteTextures\0"),
        AssemblyStep::new(DepthMask, b"glDepthMask\0"),
        AssemblyStep::new(Disable, b"glDisable\0"),
        AssemblyStep::new(DisableVertexAttribArray, b"glDisableVertexAttribArray\0"),
        AssemblyStep::new(DrawArrays, b"glDrawArrays\0"),
        AssemblyStep::new(DrawElements, b"glDrawElements\0"),
        AssemblyStep::new(Enable, b"glEnable\0"),
        AssemblyStep::new(EnableVertexAttribArray, b"glEnableVertexAttribArray\0"),
        AssemblyStep::new(Finish, b"glFinish\0"),
        AssemblyStep::new(Flush, b"glFlush\0"),
        AssemblyStep::new(FrontFace, b"glFrontFace\0"),
        AssemblyStep::new(GenBuffers, b"glGenBuffers\0"),
        AssemblyStep::new(GenTextures, b"glGenTextures\0"),
        AssemblyStep::new(GetBufferParameteriv, b"glGetBufferParameteriv\0"),
        AssemblyStep::new(GetError, b"glGetError\0"),
        AssemblyStep::new(GetFloatv, b"glGetFloatv\0"),
        AssemblyStep::new(GetIntegerv, b"glGetIntegerv\0"),
        AssemblyStep::new(GetProgramInfoLog, b"glGetProgramInfoLog\0"),
        AssemblyStep::new(GetProgramiv, b"glGetProgramiv\0"),
        AssemblyStep::new(GetShaderInfoLog, b"glGetShaderInfoLog\0"),
        AssemblyStep::new(GetShaderiv, b"glGetShaderiv\0"),
        AssemblyStep::new(GetString, b"glGetString\0"),
        AssemblyStep::new(GetUniformLocation, b"glGetUniformLocation\0"),
        AssemblyStep::new(IsTexture, b"glIsTexture\0"),
        AssemblyStep::new(LineWidth, b"glLineWidth\0"),
        AssemblyStep::new(LinkProgram, b"glLinkProgram\0"),
        AssemblyStep::new(PixelStorei, b"glPixelStorei\0"),
        AssemblyStep::new(ReadPixels, b"glReadPixels\0"),
        AssemblyStep::new(Scissor, b"glScissor\0"),
        AssemblyStep::new(ShaderSource, b"glShaderSource\0"),
        AssemblyStep::new(StencilFunc, b"glStencilFunc\0"),
        AssemblyStep::new(StencilFuncSeparate, b"glStencilFuncSeparate\0"),
        AssemblyStep::new(StencilMask, b"glStencilMask\0"),
        AssemblyStep::new(StencilMaskSeparate, b"glStencilMaskSeparate\0"),
        AssemblyStep::new(StencilOp, b"glStencilOp\0"),
        AssemblyStep::new(StencilOpSeparate, b"glStencilOpSeparate\0"),
        AssemblyStep::new(TexImage2D, b"glTexImage2D\0"),
        AssemblyStep::new(TexParameterf, b"glTexParameterf\0"),
        AssemblyStep::new(TexParameterfv, b"glTexParameterfv\0"),
        AssemblyStep::new(TexParameteri, b"glTexParameteri\0"),
        AssemblyStep::new(TexParameteriv, b"glTexParameteriv\0"),
        AssemblyStep::new(TexSubImage2D, b"glTexSubImage2D\0"),
        AssemblyStep::new(Uniform1f, b"glUniform1f\0"),
        AssemblyStep::new(Uniform1fv, b"glUniform1fv\0"),
        AssemblyStep::new(Uniform1i, b"glUniform1i\0"),
        AssemblyStep::new(Uniform1iv, b"glUniform1iv\0"),
        AssemblyStep::new(Uniform2f, b"glUniform2f\0"),
        AssemblyStep::new(Uniform2fv, b"glUniform2fv\0"),
        AssemblyStep::new(Uniform2i, b"glUniform2i\0"),
        AssemblyStep::new(Uniform2iv, b"glUniform2iv\0"),
        AssemblyStep::new(Uniform3f, b"glUniform3f\0"),
        AssemblyStep::new(Uniform3fv, b"glUniform3fv\0"),
        AssemblyStep::new(Uniform3i, b"glUniform3i\0"),
        AssemblyStep::new(Uniform3iv, b"glUniform3iv\0"),
        AssemblyStep::new(Uniform4f, b"glUniform4f\0"),
        AssemblyStep::new(Uniform4fv, b"glUniform4fv\0"),
        AssemblyStep::new(Uniform4i, b"glUniform4i\0"),
        AssemblyStep::new(Uniform4iv, b"glUniform4iv\0"),
        AssemblyStep::new(UniformMatrix2fv, b"glUniformMatrix2fv\0"),
        AssemblyStep::new(UniformMatrix3fv, b"glUniformMatrix3fv\0"),
        AssemblyStep::new(UniformMatrix4fv, b"glUniformMatrix4fv\0"),
        AssemblyStep::new(UseProgram, b"glUseProgram\0"),
        AssemblyStep::new(VertexAttrib1f, b"glVertexAttrib1f\0"),
        AssemblyStep::new(VertexAttrib2fv, b"glVertexAttrib2fv\0"),
        AssemblyStep::new(VertexAttrib3fv, b"glVertexAttrib3fv\0"),
        AssemblyStep::new(VertexAttrib4fv, b"glVertexAttrib4fv\0"),
        AssemblyStep::new(VertexAttribPointer, b"glVertexAttribPointer\0"),
        AssemblyStep::new(Viewport, b"glViewport\0"),
    ];
    out.extend_from_slice(BASE);
}

/// Helper to push core FBO functions (un-suffixed).
fn push_fbo_functions(out: &mut Vec<AssemblyStep>) {
    use GlFuncId::*;
    const FBO: &[AssemblyStep] = &[
        AssemblyStep::new(BindFramebuffer, b"glBindFramebuffer\0"),
        AssemblyStep::new(BindRenderbuffer, b"glBindRenderbuffer\0"),
        AssemblyStep::new(CheckFramebufferStatus, b"glCheckFramebufferStatus\0"),
        AssemblyStep::new(DeleteFramebuffers, b"glDeleteFramebuffers\0"),
        AssemblyStep::new(DeleteRenderbuffers, b"glDeleteRenderbuffers\0"),
        AssemblyStep::new(FramebufferRenderbuffer, b"glFramebufferRenderbuffer\0"),
        AssemblyStep::new(FramebufferTexture2D, b"glFramebufferTexture2D\0"),
        AssemblyStep::new(GenFramebuffers, b"glGenFramebuffers\0"),
        AssemblyStep::new(GenRenderbuffers, b"glGenRenderbuffers\0"),
        AssemblyStep::new(GenerateMipmap, b"glGenerateMipmap\0"),
        AssemblyStep::new(
            GetFramebufferAttachmentParameteriv,
            b"glGetFramebufferAttachmentParameteriv\0",
        ),
        AssemblyStep::new(
            GetRenderbufferParameteriv,
            b"glGetRenderbufferParameteriv\0",
        ),
        AssemblyStep::new(RenderbufferStorage, b"glRenderbufferStorage\0"),
    ];
    out.extend_from_slice(FBO);
}

/// Helper to push EXT-suffixed FBO functions.
fn push_fbo_functions_ext(out: &mut Vec<AssemblyStep>) {
    use GlFuncId::*;
    const FBO_EXT: &[AssemblyStep] = &[
        AssemblyStep::new(BindFramebuffer, b"glBindFramebufferEXT\0"),
        AssemblyStep::new(BindRenderbuffer, b"glBindRenderbufferEXT\0"),
        AssemblyStep::new(CheckFramebufferStatus, b"glCheckFramebufferStatusEXT\0"),
        AssemblyStep::new(DeleteFramebuffers, b"glDeleteFramebuffersEXT\0"),
        AssemblyStep::new(DeleteRenderbuffers, b"glDeleteRenderbuffersEXT\0"),
        AssemblyStep::new(FramebufferRenderbuffer, b"glFramebufferRenderbufferEXT\0"),
        AssemblyStep::new(FramebufferTexture2D, b"glFramebufferTexture2DEXT\0"),
        AssemblyStep::new(GenFramebuffers, b"glGenFramebuffersEXT\0"),
        AssemblyStep::new(GenRenderbuffers, b"glGenRenderbuffersEXT\0"),
        AssemblyStep::new(GenerateMipmap, b"glGenerateMipmapEXT\0"),
        AssemblyStep::new(
            GetFramebufferAttachmentParameteriv,
            b"glGetFramebufferAttachmentParameterivEXT\0",
        ),
        AssemblyStep::new(
            GetRenderbufferParameteriv,
            b"glGetRenderbufferParameterivEXT\0",
        ),
        AssemblyStep::new(RenderbufferStorage, b"glRenderbufferStorageEXT\0"),
    ];
    out.extend_from_slice(FBO_EXT);
}

// ============================================================================
// Desktop GL Interface Assembly (GrGLAssembleGLInterfaceAutogen.cpp)
// ============================================================================

/// Builds the exact ordered list of proc lookups for `GrGLMakeAssembledGLInterface`.
pub fn plan_gl_interface_assembly<F: Fn(&str) -> bool>(
    gl_ver_val: GrGLVersion,
    has_ext: F,
) -> Vec<AssemblyStep> {
    use GlFuncId::*;
    let mut out = Vec::with_capacity(210);
    push_common_base_functions(&mut out);
    let mut push = |id: GlFuncId, name: &'static [u8]| out.push(AssemblyStep::new(id, name));

    push(DrawBuffer, b"glDrawBuffer\0");
    push(PolygonMode, b"glPolygonMode\0");

    if gl_ver_val >= gl_ver(3, 0) {
        push(GetStringi, b"glGetStringi\0");
    }

    if gl_ver_val >= gl_ver(4, 2) {
        push(MemoryBarrier, b"glMemoryBarrier\0");
    }

    if gl_ver_val >= gl_ver(3, 0) || has_ext("GL_ARB_vertex_array_object") {
        push(BindVertexArray, b"glBindVertexArray\0");
        push(DeleteVertexArrays, b"glDeleteVertexArrays\0");
        push(GenVertexArrays, b"glGenVertexArrays\0");
    } else if has_ext("GL_APPLE_vertex_array_object") {
        push(BindVertexArray, b"glBindVertexArrayAPPLE\0");
        push(DeleteVertexArrays, b"glDeleteVertexArraysAPPLE\0");
        push(GenVertexArrays, b"glGenVertexArraysAPPLE\0");
    }

    if gl_ver_val >= gl_ver(4, 0) || has_ext("GL_ARB_tessellation_shader") {
        push(PatchParameteri, b"glPatchParameteri\0");
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(BindFragDataLocation, b"glBindFragDataLocation\0");
    }

    if gl_ver_val >= gl_ver(3, 3) || has_ext("GL_ARB_blend_func_extended") {
        push(BindFragDataLocationIndexed, b"glBindFragDataLocationIndexed\0");
    }

    if has_ext("GL_KHR_blend_equation_advanced") {
        push(BlendBarrier, b"glBlendBarrierKHR\0");
    } else if has_ext("GL_NV_blend_equation_advanced") {
        push(BlendBarrier, b"glBlendBarrierNV\0");
    }

    if gl_ver_val >= gl_ver(4, 4) || has_ext("GL_ARB_clear_texture") {
        push(ClearTexImage, b"glClearTexImage\0");
        push(ClearTexSubImage, b"glClearTexSubImage\0");
    }

    if gl_ver_val >= gl_ver(3, 1) || has_ext("GL_ARB_draw_instanced") {
        push(DrawArraysInstanced, b"glDrawArraysInstanced\0");
        push(DrawElementsInstanced, b"glDrawElementsInstanced\0");
    } else if has_ext("GL_EXT_draw_instanced") {
        push(DrawArraysInstanced, b"glDrawArraysInstancedEXT\0");
        push(DrawElementsInstanced, b"glDrawElementsInstancedEXT\0");
    }

    if gl_ver_val >= gl_ver(4, 2) || has_ext("GL_ARB_base_instance") {
        push(
            DrawArraysInstancedBaseInstance,
            b"glDrawArraysInstancedBaseInstance\0",
        );
        push(
            DrawElementsInstancedBaseVertexBaseInstance,
            b"glDrawElementsInstancedBaseVertexBaseInstance\0",
        );
    }

    push(DrawBuffers, b"glDrawBuffers\0");
    push(ReadBuffer, b"glReadBuffer\0");

    if gl_ver_val >= gl_ver(4, 0) || has_ext("GL_ARB_draw_indirect") {
        push(DrawArraysIndirect, b"glDrawArraysIndirect\0");
        push(DrawElementsIndirect, b"glDrawElementsIndirect\0");
    }

    push(DrawRangeElements, b"glDrawRangeElements\0");

    if gl_ver_val >= gl_ver(3, 2) || has_ext("GL_ARB_texture_multisample") {
        push(GetMultisamplefv, b"glGetMultisamplefv\0");
    }

    push(GetTexLevelParameteriv, b"glGetTexLevelParameteriv\0");

    if gl_ver_val >= gl_ver(4, 3) || has_ext("GL_ARB_multi_draw_indirect") {
        push(MultiDrawArraysIndirect, b"glMultiDrawArraysIndirect\0");
        push(MultiDrawElementsIndirect, b"glMultiDrawElementsIndirect\0");
    }

    if gl_ver_val >= gl_ver(3, 1) {
        push(TexBuffer, b"glTexBuffer\0");
    }

    if gl_ver_val >= gl_ver(4, 3) {
        push(TexBufferRange, b"glTexBufferRange\0");
    }

    if gl_ver_val >= gl_ver(4, 2) || has_ext("GL_ARB_texture_storage") {
        push(TexStorage2D, b"glTexStorage2D\0");
    } else if has_ext("GL_EXT_texture_storage") {
        push(TexStorage2D, b"glTexStorage2DEXT\0");
    }

    if gl_ver_val >= gl_ver(4, 5) || has_ext("GL_ARB_texture_barrier") {
        push(TextureBarrier, b"glTextureBarrier\0");
    } else if has_ext("GL_NV_texture_barrier") {
        push(TextureBarrier, b"glTextureBarrierNV\0");
    }

    if gl_ver_val >= gl_ver(3, 2) || has_ext("GL_ARB_instanced_arrays") {
        push(VertexAttribDivisor, b"glVertexAttribDivisor\0");
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(VertexAttribIPointer, b"glVertexAttribIPointer\0");
    }

    if gl_ver_val >= gl_ver(3, 0) || has_ext("GL_ARB_framebuffer_object") {
        push_fbo_functions(&mut out);
    } else if has_ext("GL_EXT_framebuffer_object") {
        push_fbo_functions_ext(&mut out);
    }

    if gl_ver_val >= gl_ver(3, 0) || has_ext("GL_ARB_framebuffer_object") {
        out.push(AssemblyStep::new(BlitFramebuffer, b"glBlitFramebuffer\0"));
    } else if has_ext("GL_EXT_framebuffer_blit") {
        out.push(AssemblyStep::new(BlitFramebuffer, b"glBlitFramebufferEXT\0"));
    }

    if gl_ver_val >= gl_ver(3, 0) || has_ext("GL_ARB_framebuffer_object") {
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisample,
            b"glRenderbufferStorageMultisample\0",
        ));
    } else if has_ext("GL_EXT_framebuffer_multisample") {
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisample,
            b"glRenderbufferStorageMultisampleEXT\0",
        ));
    }

    out.push(AssemblyStep::new(MapBuffer, b"glMapBuffer\0"));
    out.push(AssemblyStep::new(UnmapBuffer, b"glUnmapBuffer\0"));

    if gl_ver_val >= gl_ver(3, 0) || has_ext("GL_ARB_map_buffer_range") {
        out.push(AssemblyStep::new(
            FlushMappedBufferRange,
            b"glFlushMappedBufferRange\0",
        ));
        out.push(AssemblyStep::new(MapBufferRange, b"glMapBufferRange\0"));
    }

    if has_ext("GL_EXT_debug_marker") {
        out.push(AssemblyStep::new(InsertEventMarker, b"glInsertEventMarkerEXT\0"));
        out.push(AssemblyStep::new(PopGroupMarker, b"glPopGroupMarkerEXT\0"));
        out.push(AssemblyStep::new(PushGroupMarker, b"glPushGroupMarkerEXT\0"));
    }

    if gl_ver_val >= gl_ver(3, 1) || has_ext("GL_ARB_copy_buffer") {
        out.push(AssemblyStep::new(CopyBufferSubData, b"glCopyBufferSubData\0"));
    }

    if gl_ver_val >= gl_ver(4, 3) || has_ext("GL_KHR_debug") {
        out.push(AssemblyStep::new(
            DebugMessageCallback,
            b"glDebugMessageCallback\0",
        ));
        out.push(AssemblyStep::new(
            DebugMessageControl,
            b"glDebugMessageControl\0",
        ));
        out.push(AssemblyStep::new(
            DebugMessageInsert,
            b"glDebugMessageInsert\0",
        ));
        out.push(AssemblyStep::new(
            GetDebugMessageLog,
            b"glGetDebugMessageLog\0",
        ));
        out.push(AssemblyStep::new(ObjectLabel, b"glObjectLabel\0"));
        out.push(AssemblyStep::new(PopDebugGroup, b"glPopDebugGroup\0"));
        out.push(AssemblyStep::new(PushDebugGroup, b"glPushDebugGroup\0"));
    }

    if has_ext("GL_EXT_window_rectangles") {
        out.push(AssemblyStep::new(WindowRectangles, b"glWindowRectanglesEXT\0"));
    }

    if gl_ver_val >= gl_ver(3, 2) || has_ext("GL_ARB_sync") {
        out.push(AssemblyStep::new(ClientWaitSync, b"glClientWaitSync\0"));
        out.push(AssemblyStep::new(DeleteSync, b"glDeleteSync\0"));
        out.push(AssemblyStep::new(FenceSync, b"glFenceSync\0"));
        out.push(AssemblyStep::new(IsSync, b"glIsSync\0"));
        out.push(AssemblyStep::new(WaitSync, b"glWaitSync\0"));
    }

    if gl_ver_val >= gl_ver(4, 2) || has_ext("GL_ARB_internalformat_query") {
        out.push(AssemblyStep::new(
            GetInternalformativ,
            b"glGetInternalformativ\0",
        ));
    }

    if gl_ver_val >= gl_ver(4, 1) {
        out.push(AssemblyStep::new(GetProgramBinary, b"glGetProgramBinary\0"));
        out.push(AssemblyStep::new(ProgramBinary, b"glProgramBinary\0"));
        out.push(AssemblyStep::new(ProgramParameteri, b"glProgramParameteri\0"));
    }

    if gl_ver_val >= gl_ver(3, 2) || has_ext("GL_ARB_sampler_objects") {
        out.push(AssemblyStep::new(BindSampler, b"glBindSampler\0"));
        out.push(AssemblyStep::new(DeleteSamplers, b"glDeleteSamplers\0"));
        out.push(AssemblyStep::new(GenSamplers, b"glGenSamplers\0"));
        out.push(AssemblyStep::new(SamplerParameterf, b"glSamplerParameterf\0"));
        out.push(AssemblyStep::new(SamplerParameteri, b"glSamplerParameteri\0"));
        out.push(AssemblyStep::new(SamplerParameteriv, b"glSamplerParameteriv\0"));
    }

    out.push(AssemblyStep::new(BeginQuery, b"glBeginQuery\0"));
    out.push(AssemblyStep::new(DeleteQueries, b"glDeleteQueries\0"));
    out.push(AssemblyStep::new(EndQuery, b"glEndQuery\0"));
    out.push(AssemblyStep::new(GenQueries, b"glGenQueries\0"));
    out.push(AssemblyStep::new(GetQueryObjectuiv, b"glGetQueryObjectuiv\0"));
    out.push(AssemblyStep::new(GetQueryiv, b"glGetQueryiv\0"));

    if gl_ver_val >= gl_ver(3, 3) || has_ext("GL_ARB_timer_query") {
        out.push(AssemblyStep::new(QueryCounter, b"glQueryCounter\0"));
    }

    if gl_ver_val >= gl_ver(3, 3) || has_ext("GL_ARB_timer_query") {
        out.push(AssemblyStep::new(GetQueryObjecti64v, b"glGetQueryObjecti64v\0"));
        out.push(AssemblyStep::new(
            GetQueryObjectui64v,
            b"glGetQueryObjectui64v\0",
        ));
    } else if has_ext("GL_EXT_timer_query") {
        out.push(AssemblyStep::new(
            GetQueryObjecti64v,
            b"glGetQueryObjecti64vEXT\0",
        ));
        out.push(AssemblyStep::new(
            GetQueryObjectui64v,
            b"glGetQueryObjectui64vEXT\0",
        ));
    }

    if gl_ver_val >= gl_ver(4, 3) || has_ext("GL_ARB_invalidate_subdata") {
        out.push(AssemblyStep::new(
            InvalidateBufferData,
            b"glInvalidateBufferData\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateBufferSubData,
            b"glInvalidateBufferSubData\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateTexImage,
            b"glInvalidateTexImage\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateTexSubImage,
            b"glInvalidateTexSubImage\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateFramebuffer,
            b"glInvalidateFramebuffer\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateSubFramebuffer,
            b"glInvalidateSubFramebuffer\0",
        ));
    }

    if gl_ver_val >= gl_ver(4, 3) || has_ext("GL_ARB_ES2_compatibility") {
        out.push(AssemblyStep::new(
            GetShaderPrecisionFormat,
            b"glGetShaderPrecisionFormat\0",
        ));
    }

    if has_ext("GL_NV_fence") {
        out.push(AssemblyStep::new(DeleteFences, b"glDeleteFencesNV\0"));
        out.push(AssemblyStep::new(FinishFence, b"glFinishFenceNV\0"));
        out.push(AssemblyStep::new(GenFences, b"glGenFencesNV\0"));
        out.push(AssemblyStep::new(SetFence, b"glSetFenceNV\0"));
        out.push(AssemblyStep::new(TestFence, b"glTestFenceNV\0"));
    }

    out
}

// ============================================================================
// GLES Interface Assembly (GrGLAssembleGLESInterfaceAutogen.cpp)
// ============================================================================

/// Builds the exact ordered list of proc lookups for `GrGLMakeAssembledGLESInterface`.
pub fn plan_gles_interface_assembly<F: Fn(&str) -> bool>(
    gl_ver_val: GrGLVersion,
    has_ext: F,
) -> Vec<AssemblyStep> {
    use GlFuncId::*;
    let mut out = Vec::with_capacity(210);
    push_common_base_functions(&mut out);
    let mut push = |id: GlFuncId, name: &'static [u8]| out.push(AssemblyStep::new(id, name));

    if gl_ver_val >= gl_ver(3, 0) {
        push(GetStringi, b"glGetStringi\0");
    }

    if gl_ver_val >= gl_ver(3, 1) {
        push(MemoryBarrier, b"glMemoryBarrier\0");
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(BindVertexArray, b"glBindVertexArray\0");
        push(DeleteVertexArrays, b"glDeleteVertexArrays\0");
        push(GenVertexArrays, b"glGenVertexArrays\0");
    } else if has_ext("GL_OES_vertex_array_object") {
        push(BindVertexArray, b"glBindVertexArrayOES\0");
        push(DeleteVertexArrays, b"glDeleteVertexArraysOES\0");
        push(GenVertexArrays, b"glGenVertexArraysOES\0");
    }

    if gl_ver_val >= gl_ver(3, 2) {
        push(PatchParameteri, b"glPatchParameteri\0");
    } else if has_ext("GL_OES_tessellation_shader") {
        push(PatchParameteri, b"glPatchParameteriOES\0");
    }

    if gl_ver_val >= gl_ver(3, 0) && has_ext("GL_EXT_blend_func_extended") {
        push(BindFragDataLocation, b"glBindFragDataLocationEXT\0");
        push(
            BindFragDataLocationIndexed,
            b"glBindFragDataLocationIndexedEXT\0",
        );
    }

    if has_ext("GL_KHR_blend_equation_advanced") {
        push(BlendBarrier, b"glBlendBarrierKHR\0");
    } else if has_ext("GL_NV_blend_equation_advanced") {
        push(BlendBarrier, b"glBlendBarrierNV\0");
    }

    if has_ext("GL_EXT_clear_texture") {
        push(ClearTexImage, b"glClearTexImageEXT\0");
        push(ClearTexSubImage, b"glClearTexSubImageEXT\0");
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(DrawArraysInstanced, b"glDrawArraysInstanced\0");
        push(DrawElementsInstanced, b"glDrawElementsInstanced\0");
    } else if has_ext("GL_EXT_draw_instanced") {
        push(DrawArraysInstanced, b"glDrawArraysInstancedEXT\0");
        push(DrawElementsInstanced, b"glDrawElementsInstancedEXT\0");
    } else if has_ext("GL_ANGLE_instanced_arrays") {
        push(DrawArraysInstanced, b"glDrawArraysInstancedANGLE\0");
        push(DrawElementsInstanced, b"glDrawElementsInstancedANGLE\0");
    }

    if has_ext("GL_EXT_base_instance") {
        push(
            DrawArraysInstancedBaseInstance,
            b"glDrawArraysInstancedBaseInstanceEXT\0",
        );
        push(
            DrawElementsInstancedBaseVertexBaseInstance,
            b"glDrawElementsInstancedBaseVertexBaseInstanceEXT\0",
        );
    } else if has_ext("GL_ANGLE_base_vertex_base_instance") {
        push(
            DrawArraysInstancedBaseInstance,
            b"glDrawArraysInstancedBaseInstanceANGLE\0",
        );
        push(
            DrawElementsInstancedBaseVertexBaseInstance,
            b"glDrawElementsInstancedBaseVertexBaseInstanceANGLE\0",
        );
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(DrawBuffers, b"glDrawBuffers\0");
        push(ReadBuffer, b"glReadBuffer\0");
    }

    if gl_ver_val >= gl_ver(3, 1) {
        push(DrawArraysIndirect, b"glDrawArraysIndirect\0");
        push(DrawElementsIndirect, b"glDrawElementsIndirect\0");
    }

    if has_ext("GL_ANGLE_base_vertex_base_instance") {
        push(
            MultiDrawArraysInstancedBaseInstance,
            b"glMultiDrawArraysInstancedBaseInstanceANGLE\0",
        );
        push(
            MultiDrawElementsInstancedBaseVertexBaseInstance,
            b"glMultiDrawElementsInstancedBaseVertexBaseInstanceANGLE\0",
        );
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(DrawRangeElements, b"glDrawRangeElements\0");
    }

    if gl_ver_val >= gl_ver(3, 1) {
        push(GetMultisamplefv, b"glGetMultisamplefv\0");
        push(GetTexLevelParameteriv, b"glGetTexLevelParameteriv\0");
    }

    if has_ext("GL_EXT_multi_draw_indirect") {
        push(MultiDrawArraysIndirect, b"glMultiDrawArraysIndirectEXT\0");
        push(
            MultiDrawElementsIndirect,
            b"glMultiDrawElementsIndirectEXT\0",
        );
    }

    if gl_ver_val >= gl_ver(3, 2) {
        push(TexBuffer, b"glTexBuffer\0");
    } else if has_ext("GL_OES_texture_buffer") {
        push(TexBuffer, b"glTexBufferOES\0");
    } else if has_ext("GL_EXT_texture_buffer") {
        push(TexBuffer, b"glTexBufferEXT\0");
    }

    if gl_ver_val >= gl_ver(3, 2) {
        push(TexBufferRange, b"glTexBufferRange\0");
    } else if has_ext("GL_OES_texture_buffer") {
        push(TexBufferRange, b"glTexBufferRangeOES\0");
    } else if has_ext("GL_EXT_texture_buffer") {
        push(TexBufferRange, b"glTexBufferRangeEXT\0");
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(TexStorage2D, b"glTexStorage2D\0");
    } else if has_ext("GL_EXT_texture_storage") {
        push(TexStorage2D, b"glTexStorage2DEXT\0");
    }

    if has_ext("GL_NV_texture_barrier") {
        push(TextureBarrier, b"glTextureBarrierNV\0");
    }

    if has_ext("GL_EXT_discard_framebuffer") {
        push(DiscardFramebuffer, b"glDiscardFramebufferEXT\0");
    }

    if has_ext("GL_QCOM_tiled_rendering") {
        push(EndTiling, b"glEndTilingQCOM\0");
        push(StartTiling, b"glStartTilingQCOM\0");
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(VertexAttribDivisor, b"glVertexAttribDivisor\0");
    } else if has_ext("GL_EXT_instanced_arrays") {
        push(VertexAttribDivisor, b"glVertexAttribDivisorEXT\0");
    } else if has_ext("GL_ANGLE_instanced_arrays") {
        push(VertexAttribDivisor, b"glVertexAttribDivisorANGLE\0");
    }

    if gl_ver_val >= gl_ver(3, 0) {
        push(VertexAttribIPointer, b"glVertexAttribIPointer\0");
    }

    push_fbo_functions(&mut out);

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(BlitFramebuffer, b"glBlitFramebuffer\0"));
    } else if has_ext("GL_NV_framebuffer_blit") {
        out.push(AssemblyStep::new(BlitFramebuffer, b"glBlitFramebufferNV\0"));
    } else if has_ext("GL_CHROMIUM_framebuffer_multisample") {
        out.push(AssemblyStep::new(
            BlitFramebuffer,
            b"glBlitFramebufferCHROMIUM\0",
        ));
    } else if has_ext("GL_ANGLE_framebuffer_blit") {
        out.push(AssemblyStep::new(
            BlitFramebuffer,
            b"glBlitFramebufferANGLE\0",
        ));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisample,
            b"glRenderbufferStorageMultisample\0",
        ));
    } else if has_ext("GL_CHROMIUM_framebuffer_multisample") {
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisample,
            b"glRenderbufferStorageMultisampleCHROMIUM\0",
        ));
    } else if has_ext("GL_ANGLE_framebuffer_multisample") {
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisample,
            b"glRenderbufferStorageMultisampleANGLE\0",
        ));
    }

    if has_ext("GL_CHROMIUM_map_sub") {
        out.push(AssemblyStep::new(
            MapBufferSubData,
            b"glMapBufferSubDataCHROMIUM\0",
        ));
        out.push(AssemblyStep::new(
            MapTexSubImage2D,
            b"glMapTexSubImage2DCHROMIUM\0",
        ));
        out.push(AssemblyStep::new(
            UnmapBufferSubData,
            b"glUnmapBufferSubDataCHROMIUM\0",
        ));
        out.push(AssemblyStep::new(
            UnmapTexSubImage2D,
            b"glUnmapTexSubImage2DCHROMIUM\0",
        ));
    }

    if has_ext("GL_EXT_multisampled_render_to_texture") {
        out.push(AssemblyStep::new(
            FramebufferTexture2DMultisample,
            b"glFramebufferTexture2DMultisampleEXT\0",
        ));
    } else if has_ext("GL_IMG_multisampled_render_to_texture") {
        out.push(AssemblyStep::new(
            FramebufferTexture2DMultisample,
            b"glFramebufferTexture2DMultisampleIMG\0",
        ));
    }

    if has_ext("GL_EXT_multisampled_render_to_texture") {
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisampleES2EXT,
            b"glRenderbufferStorageMultisampleEXT\0",
        ));
    }
    // Note: intentionally not `else if` — matches GrGLAssembleGLESInterfaceAutogen.cpp lines 338-344!
    if has_ext("GL_IMG_multisampled_render_to_texture") {
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisampleES2EXT,
            b"glRenderbufferStorageMultisampleIMG\0",
        ));
    }

    if has_ext("GL_APPLE_framebuffer_multisample") {
        out.push(AssemblyStep::new(
            ResolveMultisampleFramebuffer,
            b"glResolveMultisampleFramebufferAPPLE\0",
        ));
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisampleES2APPLE,
            b"glRenderbufferStorageMultisampleAPPLE\0",
        ));
    }

    if has_ext("GL_OES_mapbuffer") {
        out.push(AssemblyStep::new(MapBuffer, b"glMapBufferOES\0"));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(UnmapBuffer, b"glUnmapBuffer\0"));
    } else if has_ext("GL_OES_mapbuffer") {
        out.push(AssemblyStep::new(UnmapBuffer, b"glUnmapBufferOES\0"));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(
            FlushMappedBufferRange,
            b"glFlushMappedBufferRange\0",
        ));
        out.push(AssemblyStep::new(MapBufferRange, b"glMapBufferRange\0"));
    } else if has_ext("GL_EXT_map_buffer_range") {
        out.push(AssemblyStep::new(
            FlushMappedBufferRange,
            b"glFlushMappedBufferRangeEXT\0",
        ));
        out.push(AssemblyStep::new(MapBufferRange, b"glMapBufferRangeEXT\0"));
    }

    if has_ext("GL_EXT_debug_marker") {
        out.push(AssemblyStep::new(InsertEventMarker, b"glInsertEventMarkerEXT\0"));
        out.push(AssemblyStep::new(PopGroupMarker, b"glPopGroupMarkerEXT\0"));
        out.push(AssemblyStep::new(PushGroupMarker, b"glPushGroupMarkerEXT\0"));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(CopyBufferSubData, b"glCopyBufferSubData\0"));
    } else if has_ext("GL_NV_copy_buffer") {
        out.push(AssemblyStep::new(
            CopyBufferSubData,
            b"glCopyBufferSubDataNV\0",
        ));
    }

    if has_ext("GL_KHR_debug") {
        out.push(AssemblyStep::new(
            DebugMessageCallback,
            b"glDebugMessageCallbackKHR\0",
        ));
        out.push(AssemblyStep::new(
            DebugMessageControl,
            b"glDebugMessageControlKHR\0",
        ));
        out.push(AssemblyStep::new(
            DebugMessageInsert,
            b"glDebugMessageInsertKHR\0",
        ));
        out.push(AssemblyStep::new(
            GetDebugMessageLog,
            b"glGetDebugMessageLogKHR\0",
        ));
        out.push(AssemblyStep::new(ObjectLabel, b"glObjectLabelKHR\0"));
        out.push(AssemblyStep::new(PopDebugGroup, b"glPopDebugGroupKHR\0"));
        out.push(AssemblyStep::new(PushDebugGroup, b"glPushDebugGroupKHR\0"));
    }

    if has_ext("GL_CHROMIUM_bind_uniform_location") {
        out.push(AssemblyStep::new(
            BindUniformLocation,
            b"glBindUniformLocationCHROMIUM\0",
        ));
    }

    if has_ext("GL_EXT_window_rectangles") {
        out.push(AssemblyStep::new(WindowRectangles, b"glWindowRectanglesEXT\0"));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(ClientWaitSync, b"glClientWaitSync\0"));
        out.push(AssemblyStep::new(DeleteSync, b"glDeleteSync\0"));
        out.push(AssemblyStep::new(FenceSync, b"glFenceSync\0"));
        out.push(AssemblyStep::new(IsSync, b"glIsSync\0"));
        out.push(AssemblyStep::new(WaitSync, b"glWaitSync\0"));
    } else if has_ext("GL_APPLE_sync") {
        out.push(AssemblyStep::new(ClientWaitSync, b"glClientWaitSyncAPPLE\0"));
        out.push(AssemblyStep::new(DeleteSync, b"glDeleteSyncAPPLE\0"));
        out.push(AssemblyStep::new(FenceSync, b"glFenceSyncAPPLE\0"));
        out.push(AssemblyStep::new(IsSync, b"glIsSyncAPPLE\0"));
        out.push(AssemblyStep::new(WaitSync, b"glWaitSyncAPPLE\0"));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(
            GetInternalformativ,
            b"glGetInternalformativ\0",
        ));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(GetProgramBinary, b"glGetProgramBinary\0"));
        out.push(AssemblyStep::new(ProgramBinary, b"glProgramBinary\0"));
    } else if has_ext("GL_OES_get_program_binary") {
        out.push(AssemblyStep::new(
            GetProgramBinary,
            b"glGetProgramBinaryOES\0",
        ));
        out.push(AssemblyStep::new(ProgramBinary, b"glProgramBinaryOES\0"));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(ProgramParameteri, b"glProgramParameteri\0"));
        out.push(AssemblyStep::new(BindSampler, b"glBindSampler\0"));
        out.push(AssemblyStep::new(DeleteSamplers, b"glDeleteSamplers\0"));
        out.push(AssemblyStep::new(GenSamplers, b"glGenSamplers\0"));
        out.push(AssemblyStep::new(SamplerParameterf, b"glSamplerParameterf\0"));
        out.push(AssemblyStep::new(SamplerParameteri, b"glSamplerParameteri\0"));
        out.push(AssemblyStep::new(SamplerParameteriv, b"glSamplerParameteriv\0"));
    }

    if gl_ver_val >= gl_ver(3, 0) {
        out.push(AssemblyStep::new(BeginQuery, b"glBeginQuery\0"));
        out.push(AssemblyStep::new(DeleteQueries, b"glDeleteQueries\0"));
        out.push(AssemblyStep::new(EndQuery, b"glEndQuery\0"));
        out.push(AssemblyStep::new(GenQueries, b"glGenQueries\0"));
        out.push(AssemblyStep::new(GetQueryObjectuiv, b"glGetQueryObjectuiv\0"));
        out.push(AssemblyStep::new(GetQueryiv, b"glGetQueryiv\0"));
    } else if has_ext("GL_EXT_disjoint_timer_query") {
        out.push(AssemblyStep::new(BeginQuery, b"glBeginQueryEXT\0"));
        out.push(AssemblyStep::new(DeleteQueries, b"glDeleteQueriesEXT\0"));
        out.push(AssemblyStep::new(EndQuery, b"glEndQueryEXT\0"));
        out.push(AssemblyStep::new(GenQueries, b"glGenQueriesEXT\0"));
        out.push(AssemblyStep::new(
            GetQueryObjectuiv,
            b"glGetQueryObjectuivEXT\0",
        ));
        out.push(AssemblyStep::new(GetQueryiv, b"glGetQueryivEXT\0"));
    }

    if has_ext("GL_EXT_disjoint_timer_query") {
        out.push(AssemblyStep::new(QueryCounter, b"glQueryCounterEXT\0"));
        out.push(AssemblyStep::new(
            GetQueryObjecti64v,
            b"glGetQueryObjecti64vEXT\0",
        ));
        out.push(AssemblyStep::new(
            GetQueryObjectui64v,
            b"glGetQueryObjectui64vEXT\0",
        ));
    }

    if has_ext("GL_ARB_invalidate_subdata") {
        out.push(AssemblyStep::new(
            InvalidateBufferData,
            b"glInvalidateBufferData\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateBufferSubData,
            b"glInvalidateBufferSubData\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateTexImage,
            b"glInvalidateTexImage\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateTexSubImage,
            b"glInvalidateTexSubImage\0",
        ));
    }

    if gl_ver_val >= gl_ver(3, 0) || has_ext("GL_ARB_invalidate_subdata") {
        out.push(AssemblyStep::new(
            InvalidateFramebuffer,
            b"glInvalidateFramebuffer\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateSubFramebuffer,
            b"glInvalidateSubFramebuffer\0",
        ));
    }

    out.push(AssemblyStep::new(
        GetShaderPrecisionFormat,
        b"glGetShaderPrecisionFormat\0",
    ));

    if has_ext("GL_NV_fence") {
        out.push(AssemblyStep::new(DeleteFences, b"glDeleteFencesNV\0"));
        out.push(AssemblyStep::new(FinishFence, b"glFinishFenceNV\0"));
        out.push(AssemblyStep::new(GenFences, b"glGenFencesNV\0"));
        out.push(AssemblyStep::new(SetFence, b"glSetFenceNV\0"));
        out.push(AssemblyStep::new(TestFence, b"glTestFenceNV\0"));
    }

    out
}

/// Returns true if `GL_KHR_debug` should be stripped from a GLES interface when
/// `fDebugMessageControl` was not provided.
#[inline]
pub const fn should_remove_khr_debug_on_gles(
    has_khr_debug: bool,
    has_debug_message_control: bool,
) -> bool {
    has_khr_debug && !has_debug_message_control
}

// ============================================================================
// WebGL Interface Assembly (GrGLAssembleWebGLInterfaceAutogen.cpp)
// ============================================================================

/// Builds the exact ordered list of proc lookups for `GrGLMakeAssembledWebGLInterface`.
pub fn plan_webgl_interface_assembly<F: Fn(&str) -> bool>(
    gl_ver_val: GrGLVersion,
    has_ext: F,
) -> Vec<AssemblyStep> {
    use GlFuncId::*;
    let mut out = Vec::with_capacity(180);
    push_common_base_functions(&mut out);
    let mut push = |id: GlFuncId, name: &'static [u8]| out.push(AssemblyStep::new(id, name));

    if gl_ver_val >= gl_ver(2, 0) {
        push(GetStringi, b"glGetStringi\0");
        push(BindVertexArray, b"glBindVertexArray\0");
        push(DeleteVertexArrays, b"glDeleteVertexArrays\0");
        push(GenVertexArrays, b"glGenVertexArrays\0");
    } else if has_ext("GL_OES_vertex_array_object") || has_ext("OES_vertex_array_object") {
        push(BindVertexArray, b"glBindVertexArrayOES\0");
        push(DeleteVertexArrays, b"glDeleteVertexArraysOES\0");
        push(GenVertexArrays, b"glGenVertexArraysOES\0");
    }

    if gl_ver_val >= gl_ver(2, 0) {
        push(DrawArraysInstanced, b"glDrawArraysInstanced\0");
        push(DrawElementsInstanced, b"glDrawElementsInstanced\0");
    }

    if has_ext("GL_WEBGL_draw_instanced_base_vertex_base_instance") {
        push(
            DrawArraysInstancedBaseInstance,
            b"glDrawArraysInstancedBaseInstanceWEBGL\0",
        );
        push(
            DrawElementsInstancedBaseVertexBaseInstance,
            b"glDrawElementsInstancedBaseVertexBaseInstanceWEBGL\0",
        );
    }

    if gl_ver_val >= gl_ver(2, 0) {
        push(DrawBuffers, b"glDrawBuffers\0");
        push(ReadBuffer, b"glReadBuffer\0");
    }

    if has_ext("GL_WEBGL_multi_draw_instanced_base_vertex_base_instance") {
        push(
            MultiDrawArraysInstancedBaseInstance,
            b"glMultiDrawArraysInstancedBaseInstanceWEBGL\0",
        );
        push(
            MultiDrawElementsInstancedBaseVertexBaseInstance,
            b"glMultiDrawElementsInstancedBaseVertexBaseInstanceWEBGL\0",
        );
    }

    if gl_ver_val >= gl_ver(2, 0) {
        push(DrawRangeElements, b"glDrawRangeElements\0");
        push(TexStorage2D, b"glTexStorage2D\0");
        push(VertexAttribDivisor, b"glVertexAttribDivisor\0");
        push(VertexAttribIPointer, b"glVertexAttribIPointer\0");
    }

    push_fbo_functions(&mut out);

    if gl_ver_val >= gl_ver(2, 0) {
        out.push(AssemblyStep::new(BlitFramebuffer, b"glBlitFramebuffer\0"));
        out.push(AssemblyStep::new(
            RenderbufferStorageMultisample,
            b"glRenderbufferStorageMultisample\0",
        ));
        out.push(AssemblyStep::new(CopyBufferSubData, b"glCopyBufferSubData\0"));
        out.push(AssemblyStep::new(ClientWaitSync, b"glClientWaitSync\0"));
        out.push(AssemblyStep::new(DeleteSync, b"glDeleteSync\0"));
        out.push(AssemblyStep::new(FenceSync, b"glFenceSync\0"));
        out.push(AssemblyStep::new(IsSync, b"glIsSync\0"));
        out.push(AssemblyStep::new(WaitSync, b"glWaitSync\0"));
        out.push(AssemblyStep::new(BindSampler, b"glBindSampler\0"));
        out.push(AssemblyStep::new(DeleteSamplers, b"glDeleteSamplers\0"));
        out.push(AssemblyStep::new(GenSamplers, b"glGenSamplers\0"));
        out.push(AssemblyStep::new(SamplerParameterf, b"glSamplerParameterf\0"));
        out.push(AssemblyStep::new(SamplerParameteri, b"glSamplerParameteri\0"));
        out.push(AssemblyStep::new(SamplerParameteriv, b"glSamplerParameteriv\0"));
        out.push(AssemblyStep::new(BeginQuery, b"glBeginQuery\0"));
        out.push(AssemblyStep::new(DeleteQueries, b"glDeleteQueries\0"));
        out.push(AssemblyStep::new(EndQuery, b"glEndQuery\0"));
        out.push(AssemblyStep::new(GenQueries, b"glGenQueries\0"));
        out.push(AssemblyStep::new(GetQueryObjectuiv, b"glGetQueryObjectuiv\0"));
        out.push(AssemblyStep::new(GetQueryiv, b"glGetQueryiv\0"));
    } else if has_ext("GL_EXT_disjoint_timer_query") || has_ext("EXT_disjoint_timer_query") {
        out.push(AssemblyStep::new(BeginQuery, b"glBeginQueryEXT\0"));
        out.push(AssemblyStep::new(DeleteQueries, b"glDeleteQueriesEXT\0"));
        out.push(AssemblyStep::new(EndQuery, b"glEndQueryEXT\0"));
        out.push(AssemblyStep::new(GenQueries, b"glGenQueriesEXT\0"));
        out.push(AssemblyStep::new(
            GetQueryObjectuiv,
            b"glGetQueryObjectuivEXT\0",
        ));
        out.push(AssemblyStep::new(GetQueryiv, b"glGetQueryivEXT\0"));
    }

    if has_ext("GL_EXT_disjoint_timer_query")
        || has_ext("EXT_disjoint_timer_query")
        || has_ext("GL_EXT_disjoint_timer_query_webgl2")
        || has_ext("EXT_disjoint_timer_query_webgl2")
    {
        out.push(AssemblyStep::new(QueryCounter, b"glQueryCounterEXT\0"));
        out.push(AssemblyStep::new(
            GetQueryObjecti64v,
            b"glGetQueryObjecti64vEXT\0",
        ));
        out.push(AssemblyStep::new(
            GetQueryObjectui64v,
            b"glGetQueryObjectui64vEXT\0",
        ));
    }

    if gl_ver_val >= gl_ver(2, 0) {
        out.push(AssemblyStep::new(
            InvalidateFramebuffer,
            b"glInvalidateFramebuffer\0",
        ));
        out.push(AssemblyStep::new(
            InvalidateSubFramebuffer,
            b"glInvalidateSubFramebuffer\0",
        ));
    }

    out.push(AssemblyStep::new(
        GetShaderPrecisionFormat,
        b"glGetShaderPrecisionFormat\0",
    ));

    out
}

/// Checks whether desktop GL version meets Skia's minimum (`>= 2.0` and valid).
#[inline]
pub const fn is_valid_gl_assemble_version(v: GrGLVersion) -> bool {
    v >= gl_ver(2, 0) && v != GR_GL_INVALID_VER
}

/// Checks whether GLES version meets Skia's minimum (`>= 2.0`).
#[inline]
pub const fn is_valid_gles_assemble_version(v: GrGLVersion) -> bool {
    v >= gl_ver(2, 0)
}

/// Checks whether WebGL version meets Skia's minimum (`>= 1.0`).
#[inline]
pub const fn is_valid_webgl_assemble_version(v: GrGLVersion) -> bool {
    v >= gl_ver(1, 0)
}

/// Mirrors `GrGLMakeAssembledInterface` standard dispatch (`GrGLAssembleInterface.cpp`).
#[inline]
pub fn select_assembled_interface_standard(ver_str: &str) -> GrGLStandard {
    gl_get_standard_in_use_from_string(ver_str)
}

// ============================================================================
// Interface Validation (GrGLInterfaceAutogen.cpp)
// ============================================================================

/// Mirrors `get_error_string` in `GrGLInterfaceAutogen.cpp`.
#[inline]
pub const fn gl_error_string(err: u32) -> &'static str {
    match err {
        GR_GL_NO_ERROR => "",
        GR_GL_INVALID_ENUM => "Invalid Enum",
        GR_GL_INVALID_VALUE => "Invalid Value",
        GR_GL_INVALID_OPERATION => "Invalid Operation",
        GR_GL_OUT_OF_MEMORY => "Out of Memory",
        GR_GL_CONTEXT_LOST => "Context Lost",
        _ => "Unknown",
    }
}

/// Bitmask helpers for the 205 function slots packed into `[u64; 4]`.
#[inline]
pub fn func_present(mask: &[u64; 4], id: GlFuncId) -> bool {
    let idx = id as usize;
    ((mask[idx / 64] >> (idx % 64)) & 1) != 0
}

#[inline]
pub fn set_func_present(mask: &mut [u64; 4], id: GlFuncId) {
    let idx = id as usize;
    mask[idx / 64] |= 1u64 << (idx % 64);
}

/// Full safe Rust port of `GrGLInterface::validate()` in `GrGLInterfaceAutogen.cpp`.
pub fn validate_gl_interface<F: Fn(&str) -> bool>(
    standard: GrGLStandard,
    extensions_initialized: bool,
    gl_ver_val: GrGLVersion,
    has_ext: F,
    present: &[u64; 4],
) -> bool {
    use GlFuncId::*;

    if standard == GrGLStandard::None {
        return false;
    }
    if !extensions_initialized {
        return false;
    }
    if gl_ver_val == GR_GL_INVALID_VER {
        return false;
    }

    let has_all = |ids: &[GlFuncId]| ids.iter().all(|&id| func_present(present, id));

    const REQUIRED_BASE: &[GlFuncId] = &[
        ActiveTexture,
        AttachShader,
        BindAttribLocation,
        BindBuffer,
        BindTexture,
        BlendColor,
        BlendEquation,
        BlendFunc,
        BufferData,
        BufferSubData,
        Clear,
        ClearColor,
        ClearStencil,
        ColorMask,
        CompileShader,
        CompressedTexImage2D,
        CompressedTexSubImage2D,
        CopyTexSubImage2D,
        CreateProgram,
        CreateShader,
        CullFace,
        DeleteBuffers,
        DeleteProgram,
        DeleteShader,
        DeleteTextures,
        DepthMask,
        Disable,
        DisableVertexAttribArray,
        DrawArrays,
        DrawElements,
        Enable,
        EnableVertexAttribArray,
        Finish,
        Flush,
        FrontFace,
        GenBuffers,
        GenTextures,
        GetBufferParameteriv,
        GetError,
        GetFloatv,
        GetIntegerv,
        GetProgramInfoLog,
        GetProgramiv,
        GetShaderInfoLog,
        GetShaderiv,
        GetString,
        GetUniformLocation,
        IsTexture,
        LineWidth,
        LinkProgram,
        PixelStorei,
        ReadPixels,
        Scissor,
        ShaderSource,
        StencilFunc,
        StencilFuncSeparate,
        StencilMask,
        StencilMaskSeparate,
        StencilOp,
        StencilOpSeparate,
        TexImage2D,
        TexParameterf,
        TexParameterfv,
        TexParameteri,
        TexParameteriv,
        TexSubImage2D,
        Uniform1f,
        Uniform1fv,
        Uniform1i,
        Uniform1iv,
        Uniform2f,
        Uniform2fv,
        Uniform2i,
        Uniform2iv,
        Uniform3f,
        Uniform3fv,
        Uniform3i,
        Uniform3iv,
        Uniform4f,
        Uniform4fv,
        Uniform4i,
        Uniform4iv,
        UniformMatrix2fv,
        UniformMatrix3fv,
        UniformMatrix4fv,
        UseProgram,
        VertexAttrib1f,
        VertexAttrib2fv,
        VertexAttrib3fv,
        VertexAttrib4fv,
        VertexAttribPointer,
        Viewport,
    ];
    if !has_all(REQUIRED_BASE) {
        return false;
    }

    let is_gl = standard.is_gl();
    let is_gles = standard.is_gles();
    let is_webgl = standard.is_webgl();

    if is_gl && !has_all(&[DrawBuffer, PolygonMode]) {
        return false;
    }

    if ((is_gl && gl_ver_val >= gl_ver(3, 0))
        || (is_gles && gl_ver_val >= gl_ver(3, 0))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !func_present(present, GetStringi)
    {
        return false;
    }

    if ((is_gl
        && (gl_ver_val >= gl_ver(3, 0)
            || has_ext("GL_ARB_vertex_array_object")
            || has_ext("GL_APPLE_vertex_array_object")))
        || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_OES_vertex_array_object")))
        || (is_webgl
            && (gl_ver_val >= gl_ver(2, 0)
                || has_ext("GL_OES_vertex_array_object")
                || has_ext("OES_vertex_array_object"))))
        && !has_all(&[BindVertexArray, DeleteVertexArrays, GenVertexArrays])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 0) || has_ext("GL_ARB_tessellation_shader")))
        || (is_gles && (gl_ver_val >= gl_ver(3, 2) || has_ext("GL_OES_tessellation_shader"))))
        && !func_present(present, PatchParameteri)
    {
        return false;
    }

    if ((is_gl && gl_ver_val >= gl_ver(3, 0))
        || (is_gles && gl_ver_val >= gl_ver(3, 0) && has_ext("GL_EXT_blend_func_extended")))
        && !func_present(present, BindFragDataLocation)
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(3, 3) || has_ext("GL_ARB_blend_func_extended")))
        || (is_gles && gl_ver_val >= gl_ver(3, 0) && has_ext("GL_EXT_blend_func_extended")))
        && !func_present(present, BindFragDataLocationIndexed)
    {
        return false;
    }

    if ((is_gl
        && (has_ext("GL_KHR_blend_equation_advanced") || has_ext("GL_NV_blend_equation_advanced")))
        || (is_gles
            && (has_ext("GL_KHR_blend_equation_advanced")
                || has_ext("GL_NV_blend_equation_advanced"))))
        && !func_present(present, BlendBarrier)
    {
        return false;
    }

    if ((is_gl
        && (gl_ver_val >= gl_ver(3, 1)
            || has_ext("GL_ARB_draw_instanced")
            || has_ext("GL_EXT_draw_instanced")))
        || (is_gles
            && (gl_ver_val >= gl_ver(3, 0)
                || has_ext("GL_EXT_draw_instanced")
                || has_ext("GL_ANGLE_instanced_arrays")))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !has_all(&[DrawArraysInstanced, DrawElementsInstanced])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 2) || has_ext("GL_ARB_base_instance")))
        || (is_gles
            && (has_ext("GL_EXT_base_instance")
                || has_ext("GL_ANGLE_base_vertex_base_instance")))
        || (is_webgl && has_ext("GL_WEBGL_draw_instanced_base_vertex_base_instance")))
        && !has_all(&[
            DrawArraysInstancedBaseInstance,
            DrawElementsInstancedBaseVertexBaseInstance,
        ])
    {
        return false;
    }

    if (is_gl
        || (is_gles && gl_ver_val >= gl_ver(3, 0))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !has_all(&[DrawBuffers, ReadBuffer])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 0) || has_ext("GL_ARB_draw_indirect")))
        || (is_gles && gl_ver_val >= gl_ver(3, 1)))
        && !has_all(&[DrawArraysIndirect, DrawElementsIndirect])
    {
        return false;
    }

    if ((is_gles && has_ext("GL_ANGLE_base_vertex_base_instance"))
        || (is_webgl && has_ext("GL_WEBGL_multi_draw_instanced_base_vertex_base_instance")))
        && !has_all(&[
            MultiDrawArraysInstancedBaseInstance,
            MultiDrawElementsInstancedBaseVertexBaseInstance,
        ])
    {
        return false;
    }

    if (is_gl
        || (is_gles && gl_ver_val >= gl_ver(3, 0))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !func_present(present, DrawRangeElements)
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(3, 2) || has_ext("GL_ARB_texture_multisample")))
        || (is_gles && gl_ver_val >= gl_ver(3, 1)))
        && !func_present(present, GetMultisamplefv)
    {
        return false;
    }

    if (is_gl || (is_gles && gl_ver_val >= gl_ver(3, 1)))
        && !func_present(present, GetTexLevelParameteriv)
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 3) || has_ext("GL_ARB_multi_draw_indirect")))
        || (is_gles && has_ext("GL_EXT_multi_draw_indirect")))
        && !has_all(&[MultiDrawArraysIndirect, MultiDrawElementsIndirect])
    {
        return false;
    }

    if ((is_gl && gl_ver_val >= gl_ver(3, 1))
        || (is_gles
            && (gl_ver_val >= gl_ver(3, 2)
                || has_ext("GL_OES_texture_buffer")
                || has_ext("GL_EXT_texture_buffer"))))
        && !func_present(present, TexBuffer)
    {
        return false;
    }

    if ((is_gl && gl_ver_val >= gl_ver(4, 3))
        || (is_gles
            && (gl_ver_val >= gl_ver(3, 2)
                || has_ext("GL_OES_texture_buffer")
                || has_ext("GL_EXT_texture_buffer"))))
        && !func_present(present, TexBufferRange)
    {
        return false;
    }

    if ((is_gl
        && (gl_ver_val >= gl_ver(4, 2)
            || has_ext("GL_ARB_texture_storage")
            || has_ext("GL_EXT_texture_storage")))
        || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_EXT_texture_storage")))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !func_present(present, TexStorage2D)
    {
        return false;
    }

    if ((is_gl
        && (gl_ver_val >= gl_ver(4, 5)
            || has_ext("GL_ARB_texture_barrier")
            || has_ext("GL_NV_texture_barrier")))
        || (is_gles && has_ext("GL_NV_texture_barrier")))
        && !func_present(present, TextureBarrier)
    {
        return false;
    }

    if is_gles
        && has_ext("GL_EXT_discard_framebuffer")
        && !func_present(present, DiscardFramebuffer)
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(3, 2) || has_ext("GL_ARB_instanced_arrays")))
        || (is_gles
            && (gl_ver_val >= gl_ver(3, 0)
                || has_ext("GL_EXT_instanced_arrays")
                || has_ext("GL_ANGLE_instanced_arrays")))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !func_present(present, VertexAttribDivisor)
    {
        return false;
    }

    if ((is_gl && gl_ver_val >= gl_ver(3, 0))
        || (is_gles && gl_ver_val >= gl_ver(3, 0))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !func_present(present, VertexAttribIPointer)
    {
        return false;
    }

    if ((is_gl
        && (gl_ver_val >= gl_ver(3, 0)
            || has_ext("GL_ARB_framebuffer_object")
            || has_ext("GL_EXT_framebuffer_object")))
        || is_gles
        || is_webgl)
        && !has_all(&[
            BindFramebuffer,
            BindRenderbuffer,
            CheckFramebufferStatus,
            DeleteFramebuffers,
            DeleteRenderbuffers,
            FramebufferRenderbuffer,
            FramebufferTexture2D,
            GenFramebuffers,
            GenRenderbuffers,
            GenerateMipmap,
            GetFramebufferAttachmentParameteriv,
            GetRenderbufferParameteriv,
            RenderbufferStorage,
        ])
    {
        return false;
    }

    if ((is_gl
        && (gl_ver_val >= gl_ver(3, 0)
            || has_ext("GL_ARB_framebuffer_object")
            || has_ext("GL_EXT_framebuffer_blit")))
        || (is_gles
            && (gl_ver_val >= gl_ver(3, 0)
                || has_ext("GL_NV_framebuffer_blit")
                || has_ext("GL_CHROMIUM_framebuffer_multisample")
                || has_ext("GL_ANGLE_framebuffer_blit")))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !func_present(present, BlitFramebuffer)
    {
        return false;
    }

    if ((is_gl
        && (gl_ver_val >= gl_ver(3, 0)
            || has_ext("GL_ARB_framebuffer_object")
            || has_ext("GL_EXT_framebuffer_multisample")))
        || (is_gles
            && (gl_ver_val >= gl_ver(3, 0)
                || has_ext("GL_CHROMIUM_framebuffer_multisample")
                || has_ext("GL_ANGLE_framebuffer_multisample")))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !func_present(present, RenderbufferStorageMultisample)
    {
        return false;
    }

    if is_gles
        && has_ext("GL_CHROMIUM_map_sub")
        && !has_all(&[
            MapBufferSubData,
            MapTexSubImage2D,
            UnmapBufferSubData,
            UnmapTexSubImage2D,
        ])
    {
        return false;
    }

    if is_gles
        && (has_ext("GL_EXT_multisampled_render_to_texture")
            || has_ext("GL_IMG_multisampled_render_to_texture"))
        && !func_present(present, FramebufferTexture2DMultisample)
    {
        return false;
    }

    if is_gles
        && (has_ext("GL_EXT_multisampled_render_to_texture")
            || has_ext("GL_IMG_multisampled_render_to_texture"))
        && !func_present(present, RenderbufferStorageMultisampleES2EXT)
    {
        return false;
    }

    if is_gles
        && has_ext("GL_APPLE_framebuffer_multisample")
        && !has_all(&[
            ResolveMultisampleFramebuffer,
            RenderbufferStorageMultisampleES2APPLE,
        ])
    {
        return false;
    }

    if (is_gl || (is_gles && has_ext("GL_OES_mapbuffer"))) && !func_present(present, MapBuffer) {
        return false;
    }

    if (is_gl || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_OES_mapbuffer"))))
        && !func_present(present, UnmapBuffer)
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_ARB_map_buffer_range")))
        || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_EXT_map_buffer_range"))))
        && !has_all(&[FlushMappedBufferRange, MapBufferRange])
    {
        return false;
    }

    if ((is_gl && has_ext("GL_EXT_debug_marker")) || (is_gles && has_ext("GL_EXT_debug_marker")))
        && !has_all(&[InsertEventMarker, PopGroupMarker, PushGroupMarker])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(3, 1) || has_ext("GL_ARB_copy_buffer")))
        || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_NV_copy_buffer")))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !func_present(present, CopyBufferSubData)
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 3) || has_ext("GL_KHR_debug")))
        || (is_gles && has_ext("GL_KHR_debug")))
        && !has_all(&[
            DebugMessageCallback,
            DebugMessageControl,
            DebugMessageInsert,
            GetDebugMessageLog,
            ObjectLabel,
            PopDebugGroup,
            PushDebugGroup,
        ])
    {
        return false;
    }

    if is_gles
        && has_ext("GL_CHROMIUM_bind_uniform_location")
        && !func_present(present, BindUniformLocation)
    {
        return false;
    }

    if ((is_gl && has_ext("GL_EXT_window_rectangles"))
        || (is_gles && has_ext("GL_EXT_window_rectangles")))
        && !func_present(present, WindowRectangles)
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(3, 2) || has_ext("GL_ARB_sync")))
        || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_APPLE_sync")))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !has_all(&[ClientWaitSync, DeleteSync, FenceSync, IsSync, WaitSync])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 2) || has_ext("GL_ARB_internalformat_query")))
        || (is_gles && gl_ver_val >= gl_ver(3, 0)))
        && !func_present(present, GetInternalformativ)
    {
        return false;
    }

    if ((is_gl && gl_ver_val >= gl_ver(4, 1))
        || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_OES_get_program_binary"))))
        && !has_all(&[GetProgramBinary, ProgramBinary])
    {
        return false;
    }

    if ((is_gl && gl_ver_val >= gl_ver(4, 1)) || (is_gles && gl_ver_val >= gl_ver(3, 0)))
        && !func_present(present, ProgramParameteri)
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(3, 2) || has_ext("GL_ARB_sampler_objects")))
        || (is_gles && gl_ver_val >= gl_ver(3, 0))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !has_all(&[
            BindSampler,
            DeleteSamplers,
            GenSamplers,
            SamplerParameterf,
            SamplerParameteri,
            SamplerParameteriv,
        ])
    {
        return false;
    }

    if (is_gl
        || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_EXT_disjoint_timer_query")))
        || (is_webgl
            && (gl_ver_val >= gl_ver(2, 0)
                || has_ext("GL_EXT_disjoint_timer_query")
                || has_ext("EXT_disjoint_timer_query"))))
        && !has_all(&[
            BeginQuery,
            DeleteQueries,
            EndQuery,
            GenQueries,
            GetQueryObjectuiv,
            GetQueryiv,
        ])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(3, 3) || has_ext("GL_ARB_timer_query")))
        || (is_gles && has_ext("GL_EXT_disjoint_timer_query"))
        || (is_webgl
            && (has_ext("GL_EXT_disjoint_timer_query")
                || has_ext("EXT_disjoint_timer_query")
                || has_ext("GL_EXT_disjoint_timer_query_webgl2")
                || has_ext("EXT_disjoint_timer_query_webgl2"))))
        && !func_present(present, QueryCounter)
    {
        return false;
    }

    if ((is_gl
        && (gl_ver_val >= gl_ver(3, 3)
            || has_ext("GL_ARB_timer_query")
            || has_ext("GL_EXT_timer_query")))
        || (is_gles && has_ext("GL_EXT_disjoint_timer_query"))
        || (is_webgl
            && (has_ext("GL_EXT_disjoint_timer_query")
                || has_ext("EXT_disjoint_timer_query")
                || has_ext("GL_EXT_disjoint_timer_query_webgl2")
                || has_ext("EXT_disjoint_timer_query_webgl2"))))
        && !has_all(&[GetQueryObjecti64v, GetQueryObjectui64v])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 3) || has_ext("GL_ARB_invalidate_subdata")))
        || (is_gles && has_ext("GL_ARB_invalidate_subdata")))
        && !has_all(&[
            InvalidateBufferData,
            InvalidateBufferSubData,
            InvalidateTexImage,
            InvalidateTexSubImage,
        ])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 3) || has_ext("GL_ARB_invalidate_subdata")))
        || (is_gles && (gl_ver_val >= gl_ver(3, 0) || has_ext("GL_ARB_invalidate_subdata")))
        || (is_webgl && gl_ver_val >= gl_ver(2, 0)))
        && !has_all(&[InvalidateFramebuffer, InvalidateSubFramebuffer])
    {
        return false;
    }

    if ((is_gl && (gl_ver_val >= gl_ver(4, 3) || has_ext("GL_ARB_ES2_compatibility")))
        || is_gles
        || is_webgl)
        && !func_present(present, GetShaderPrecisionFormat)
    {
        return false;
    }

    if ((is_gl && has_ext("GL_NV_fence")) || (is_gles && has_ext("GL_NV_fence")))
        && !has_all(&[DeleteFences, FinishFence, GenFences, SetFence, TestFence])
    {
        return false;
    }

    true
}

// ============================================================================
// EGL Core Function Table (egl/GrGLMakeEGLInterface.cpp + GrGLCoreFunctions.h)
// ============================================================================

/// Sorted exact table of all 107 core EGL/GLES2 functions from `GR_GL_CORE_FUNCTIONS_EACH`,
/// in exact macro expansion order!
pub const EGL_CORE_FUNCTIONS: &[&str] = &[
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

/// Looks up `name` in `EGL_CORE_FUNCTIONS`, returning its exact macro-expansion index
/// (`0..107`) or `None` if `eglGetProcAddress(name)` fallback should be used.
pub fn egl_core_function_index(name: &str) -> Option<u32> {
    // Note: `glGenerateMipmap` precedes `glGenTextures`? No, check ASCII order:
    // `glGenTextures` ('T'=84) < `glGenerateMipmap` ('e'=101)!
    // So the table isn't strictly ASCII-sorted (`glGenTextures` vs `glGenerateMipmap`).
    // Use linear search (exact match to C++ if-chain).
    EGL_CORE_FUNCTIONS
        .iter()
        .position(|&entry| entry == name)
        .map(|i| i as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gl_assembly_and_validation_roundtrip() {
        let exts = [
            "GL_ARB_framebuffer_object",
            "GL_ARB_texture_storage",
            "GL_KHR_debug",
        ];
        let has_ext = |e: &str| exts.contains(&e);
        let plan = plan_gl_interface_assembly(gl_ver(4, 6), has_ext);
        let mut present = [0u64; 4];
        for step in &plan {
            set_func_present(&mut present, step.func_id);
        }
        assert!(validate_gl_interface(
            GrGLStandard::Gl,
            true,
            gl_ver(4, 6),
            has_ext,
            &present
        ));

        // Dropping a required function (DrawBuffer) must fail validation
        let mut missing = present;
        let idx = GlFuncId::DrawBuffer as usize;
        missing[idx / 64] &= !(1u64 << (idx % 64));
        assert!(!validate_gl_interface(
            GrGLStandard::Gl,
            true,
            gl_ver(4, 6),
            has_ext,
            &missing
        ));
    }

    #[test]
    fn test_gles_assembly_and_validation_roundtrip() {
        let exts = [
            "GL_EXT_multisampled_render_to_texture",
            "GL_OES_texture_buffer",
            "GL_KHR_debug",
        ];
        let has_ext = |e: &str| exts.contains(&e);
        let plan = plan_gles_interface_assembly(gl_ver(3, 2), has_ext);
        let mut present = [0u64; 4];
        for step in &plan {
            set_func_present(&mut present, step.func_id);
        }
        assert!(validate_gl_interface(
            GrGLStandard::Gles,
            true,
            gl_ver(3, 2),
            has_ext,
            &present
        ));
        assert!(should_remove_khr_debug_on_gles(true, false));
        assert!(!should_remove_khr_debug_on_gles(true, true));
    }

    #[test]
    fn test_webgl_assembly_and_validation_roundtrip() {
        let exts = ["EXT_disjoint_timer_query_webgl2"];
        let has_ext = |e: &str| exts.contains(&e);
        let plan = plan_webgl_interface_assembly(gl_ver(2, 0), has_ext);
        let mut present = [0u64; 4];
        for step in &plan {
            set_func_present(&mut present, step.func_id);
        }
        assert!(validate_gl_interface(
            GrGLStandard::WebGl,
            true,
            gl_ver(2, 0),
            has_ext,
            &present
        ));
    }

    #[test]
    fn test_egl_core_function_lookup() {
        assert_eq!(EGL_CORE_FUNCTIONS.len(), 107);
        assert_eq!(egl_core_function_index("eglGetCurrentDisplay"), Some(0));
        assert_eq!(egl_core_function_index("glViewport"), Some(106));
        assert_eq!(egl_core_function_index("glGenerateMipmap"), Some(48));
        assert_eq!(egl_core_function_index("glGetStringi"), None);
    }

    #[test]
    fn test_gl_error_strings() {
        assert_eq!(gl_error_string(GR_GL_NO_ERROR), "");
        assert_eq!(gl_error_string(GR_GL_INVALID_ENUM), "Invalid Enum");
        assert_eq!(gl_error_string(GR_GL_OUT_OF_MEMORY), "Out of Memory");
        assert_eq!(gl_error_string(0x9999), "Unknown");
    }
}
