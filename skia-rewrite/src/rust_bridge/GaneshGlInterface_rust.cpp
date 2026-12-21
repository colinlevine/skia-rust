/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-ganesh-gl-core`:
//   - GrGLAssembleHelpers, GrGLAssembleInterface, GrGLAssemble*InterfaceAutogen,
//     GrGLInterfaceAutogen

#include "include/core/SkRefCnt.h"
#include "include/gpu/ganesh/gl/GrGLAssembleHelpers.h"
#include "include/gpu/ganesh/gl/GrGLAssembleInterface.h"
#include "include/gpu/ganesh/gl/GrGLConfig.h"
#include "include/gpu/ganesh/gl/GrGLExtensions.h"
#include "include/gpu/ganesh/gl/GrGLFunctions.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/GrGLTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTemplates.h"
#include "src/gpu/ganesh/gl/GrGLDefines.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_gl_core.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <vector>

namespace {

bool extensions_has_cb(const void* ctx, const char* ext) {
    return static_cast<const GrGLExtensions*>(ctx)->has(ext);
}

// Canonical 205-entry slot table matching `skia_rs_ganesh_gl_core::interface::GlFuncId`.
#define SKIA_RS_GL_FUNCTIONS_EACH(M)                                                           \
    M(0, ActiveTexture, GrGLActiveTextureFn)                                                   \
    M(1, AttachShader, GrGLAttachShaderFn)                                                     \
    M(2, BeginQuery, GrGLBeginQueryFn)                                                         \
    M(3, BindAttribLocation, GrGLBindAttribLocationFn)                                         \
    M(4, BindBuffer, GrGLBindBufferFn)                                                         \
    M(5, BindFragDataLocation, GrGLBindFragDataLocationFn)                                     \
    M(6, BindFragDataLocationIndexed, GrGLBindFragDataLocationIndexedFn)                       \
    M(7, BindFramebuffer, GrGLBindFramebufferFn)                                               \
    M(8, BindRenderbuffer, GrGLBindRenderbufferFn)                                             \
    M(9, BindSampler, GrGLBindSamplerFn)                                                       \
    M(10, BindTexture, GrGLBindTextureFn)                                                      \
    M(11, BindVertexArray, GrGLBindVertexArrayFn)                                              \
    M(12, BlendBarrier, GrGLBlendBarrierFn)                                                    \
    M(13, BlendColor, GrGLBlendColorFn)                                                        \
    M(14, BlendEquation, GrGLBlendEquationFn)                                                  \
    M(15, BlendFunc, GrGLBlendFuncFn)                                                          \
    M(16, BlitFramebuffer, GrGLBlitFramebufferFn)                                              \
    M(17, BufferData, GrGLBufferDataFn)                                                        \
    M(18, BufferSubData, GrGLBufferSubDataFn)                                                  \
    M(19, CheckFramebufferStatus, GrGLCheckFramebufferStatusFn)                                \
    M(20, Clear, GrGLClearFn)                                                                  \
    M(21, ClearColor, GrGLClearColorFn)                                                        \
    M(22, ClearStencil, GrGLClearStencilFn)                                                    \
    M(23, ClearTexImage, GrGLClearTexImageFn)                                                  \
    M(24, ClearTexSubImage, GrGLClearTexSubImageFn)                                            \
    M(25, ColorMask, GrGLColorMaskFn)                                                          \
    M(26, CompileShader, GrGLCompileShaderFn)                                                  \
    M(27, CompressedTexImage2D, GrGLCompressedTexImage2DFn)                                    \
    M(28, CompressedTexSubImage2D, GrGLCompressedTexSubImage2DFn)                              \
    M(29, CopyBufferSubData, GrGLCopyBufferSubDataFn)                                          \
    M(30, CopyTexSubImage2D, GrGLCopyTexSubImage2DFn)                                          \
    M(31, CreateProgram, GrGLCreateProgramFn)                                                  \
    M(32, CreateShader, GrGLCreateShaderFn)                                                    \
    M(33, CullFace, GrGLCullFaceFn)                                                            \
    M(34, DeleteBuffers, GrGLDeleteBuffersFn)                                                  \
    M(35, DeleteFences, GrGLDeleteFencesFn)                                                    \
    M(36, DeleteFramebuffers, GrGLDeleteFramebuffersFn)                                        \
    M(37, DeleteProgram, GrGLDeleteProgramFn)                                                  \
    M(38, DeleteQueries, GrGLDeleteQueriesFn)                                                  \
    M(39, DeleteRenderbuffers, GrGLDeleteRenderbuffersFn)                                      \
    M(40, DeleteSamplers, GrGLDeleteSamplersFn)                                                \
    M(41, DeleteShader, GrGLDeleteShaderFn)                                                    \
    M(42, DeleteTextures, GrGLDeleteTexturesFn)                                                \
    M(43, DeleteVertexArrays, GrGLDeleteVertexArraysFn)                                        \
    M(44, DepthMask, GrGLDepthMaskFn)                                                          \
    M(45, Disable, GrGLDisableFn)                                                              \
    M(46, DisableVertexAttribArray, GrGLDisableVertexAttribArrayFn)                            \
    M(47, DrawArrays, GrGLDrawArraysFn)                                                        \
    M(48, DrawArraysIndirect, GrGLDrawArraysIndirectFn)                                        \
    M(49, DrawArraysInstanced, GrGLDrawArraysInstancedFn)                                      \
    M(50, DrawBuffer, GrGLDrawBufferFn)                                                        \
    M(51, DrawBuffers, GrGLDrawBuffersFn)                                                      \
    M(52, DrawElements, GrGLDrawElementsFn)                                                    \
    M(53, DrawElementsIndirect, GrGLDrawElementsIndirectFn)                                    \
    M(54, DrawElementsInstanced, GrGLDrawElementsInstancedFn)                                  \
    M(55, DrawRangeElements, GrGLDrawRangeElementsFn)                                          \
    M(56, Enable, GrGLEnableFn)                                                                \
    M(57, EnableVertexAttribArray, GrGLEnableVertexAttribArrayFn)                              \
    M(58, EndQuery, GrGLEndQueryFn)                                                            \
    M(59, Finish, GrGLFinishFn)                                                                \
    M(60, FinishFence, GrGLFinishFenceFn)                                                      \
    M(61, Flush, GrGLFlushFn)                                                                  \
    M(62, FlushMappedBufferRange, GrGLFlushMappedBufferRangeFn)                                \
    M(63, FramebufferRenderbuffer, GrGLFramebufferRenderbufferFn)                              \
    M(64, FramebufferTexture2D, GrGLFramebufferTexture2DFn)                                    \
    M(65, FramebufferTexture2DMultisample, GrGLFramebufferTexture2DMultisampleFn)              \
    M(66, FrontFace, GrGLFrontFaceFn)                                                          \
    M(67, GenBuffers, GrGLGenBuffersFn)                                                        \
    M(68, GenFences, GrGLGenFencesFn)                                                          \
    M(69, GenFramebuffers, GrGLGenFramebuffersFn)                                              \
    M(70, GenerateMipmap, GrGLGenerateMipmapFn)                                                \
    M(71, GenQueries, GrGLGenQueriesFn)                                                        \
    M(72, GenRenderbuffers, GrGLGenRenderbuffersFn)                                            \
    M(73, GenSamplers, GrGLGenSamplersFn)                                                      \
    M(74, GenTextures, GrGLGenTexturesFn)                                                      \
    M(75, GenVertexArrays, GrGLGenVertexArraysFn)                                              \
    M(76, GetBufferParameteriv, GrGLGetBufferParameterivFn)                                    \
    M(77, GetError, GrGLGetErrorFn)                                                            \
    M(78, GetFramebufferAttachmentParameteriv, GrGLGetFramebufferAttachmentParameterivFn)      \
    M(79, GetFloatv, GrGLGetFloatvFn)                                                          \
    M(80, GetIntegerv, GrGLGetIntegervFn)                                                      \
    M(81, GetMultisamplefv, GrGLGetMultisamplefvFn)                                            \
    M(82, GetProgramBinary, GrGLGetProgramBinaryFn)                                            \
    M(83, GetProgramInfoLog, GrGLGetProgramInfoLogFn)                                          \
    M(84, GetProgramiv, GrGLGetProgramivFn)                                                    \
    M(85, GetQueryObjecti64v, GrGLGetQueryObjecti64vFn)                                        \
    M(86, GetQueryObjectui64v, GrGLGetQueryObjectui64vFn)                                      \
    M(87, GetQueryObjectuiv, GrGLGetQueryObjectuivFn)                                          \
    M(88, GetQueryiv, GrGLGetQueryivFn)                                                        \
    M(89, GetRenderbufferParameteriv, GrGLGetRenderbufferParameterivFn)                        \
    M(90, GetShaderInfoLog, GrGLGetShaderInfoLogFn)                                            \
    M(91, GetShaderiv, GrGLGetShaderivFn)                                                      \
    M(92, GetShaderPrecisionFormat, GrGLGetShaderPrecisionFormatFn)                            \
    M(93, GetString, GrGLGetStringFn)                                                          \
    M(94, GetStringi, GrGLGetStringiFn)                                                        \
    M(95, GetTexLevelParameteriv, GrGLGetTexLevelParameterivFn)                                \
    M(96, GetUniformLocation, GrGLGetUniformLocationFn)                                        \
    M(97, InsertEventMarker, GrGLInsertEventMarkerFn)                                          \
    M(98, InvalidateBufferData, GrGLInvalidateBufferDataFn)                                    \
    M(99, InvalidateBufferSubData, GrGLInvalidateBufferSubDataFn)                              \
    M(100, InvalidateFramebuffer, GrGLInvalidateFramebufferFn)                                 \
    M(101, InvalidateSubFramebuffer, GrGLInvalidateSubFramebufferFn)                           \
    M(102, InvalidateTexImage, GrGLInvalidateTexImageFn)                                       \
    M(103, InvalidateTexSubImage, GrGLInvalidateTexSubImageFn)                                 \
    M(104, IsTexture, GrGLIsTextureFn)                                                         \
    M(105, LineWidth, GrGLLineWidthFn)                                                         \
    M(106, LinkProgram, GrGLLinkProgramFn)                                                     \
    M(107, ProgramBinary, GrGLProgramBinaryFn)                                                 \
    M(108, ProgramParameteri, GrGLProgramParameteriFn)                                         \
    M(109, MapBuffer, GrGLMapBufferFn)                                                         \
    M(110, MapBufferRange, GrGLMapBufferRangeFn)                                               \
    M(111, MapBufferSubData, GrGLMapBufferSubDataFn)                                           \
    M(112, MapTexSubImage2D, GrGLMapTexSubImage2DFn)                                           \
    M(113, MemoryBarrier, GrGLMemoryBarrierFn)                                                 \
    M(114, DrawArraysInstancedBaseInstance, GrGLDrawArraysInstancedBaseInstanceFn)             \
    M(115, DrawElementsInstancedBaseVertexBaseInstance, GrGLDrawElementsInstancedBaseVertexBaseInstanceFn) \
    M(116, MultiDrawArraysIndirect, GrGLMultiDrawArraysIndirectFn)                             \
    M(117, MultiDrawElementsIndirect, GrGLMultiDrawElementsIndirectFn)                         \
    M(118, MultiDrawArraysInstancedBaseInstance, GrGLMultiDrawArraysInstancedBaseInstanceFn)   \
    M(119, MultiDrawElementsInstancedBaseVertexBaseInstance, GrGLMultiDrawElementsInstancedBaseVertexBaseInstanceFn) \
    M(120, PatchParameteri, GrGLPatchParameteriFn)                                             \
    M(121, PixelStorei, GrGLPixelStoreiFn)                                                     \
    M(122, PolygonMode, GrGLPolygonModeFn)                                                     \
    M(123, PopGroupMarker, GrGLPopGroupMarkerFn)                                               \
    M(124, PushGroupMarker, GrGLPushGroupMarkerFn)                                             \
    M(125, QueryCounter, GrGLQueryCounterFn)                                                   \
    M(126, ReadBuffer, GrGLReadBufferFn)                                                       \
    M(127, ReadPixels, GrGLReadPixelsFn)                                                       \
    M(128, RenderbufferStorage, GrGLRenderbufferStorageFn)                                     \
    M(129, RenderbufferStorageMultisampleES2EXT, GrGLRenderbufferStorageMultisampleFn)         \
    M(130, RenderbufferStorageMultisampleES2APPLE, GrGLRenderbufferStorageMultisampleFn)       \
    M(131, RenderbufferStorageMultisample, GrGLRenderbufferStorageMultisampleFn)               \
    M(132, BindUniformLocation, GrGLBindUniformLocationFn)                                     \
    M(133, ResolveMultisampleFramebuffer, GrGLResolveMultisampleFramebufferFn)                 \
    M(134, SamplerParameterf, GrGLSamplerParameterfFn)                                         \
    M(135, SamplerParameteri, GrGLSamplerParameteriFn)                                         \
    M(136, SamplerParameteriv, GrGLSamplerParameterivFn)                                       \
    M(137, Scissor, GrGLScissorFn)                                                             \
    M(138, SetFence, GrGLSetFenceFn)                                                           \
    M(139, ShaderSource, GrGLShaderSourceFn)                                                   \
    M(140, StencilFunc, GrGLStencilFuncFn)                                                     \
    M(141, StencilFuncSeparate, GrGLStencilFuncSeparateFn)                                     \
    M(142, StencilMask, GrGLStencilMaskFn)                                                     \
    M(143, StencilMaskSeparate, GrGLStencilMaskSeparateFn)                                     \
    M(144, StencilOp, GrGLStencilOpFn)                                                         \
    M(145, StencilOpSeparate, GrGLStencilOpSeparateFn)                                         \
    M(146, TestFence, GrGLTestFenceFn)                                                         \
    M(147, TexBuffer, GrGLTexBufferFn)                                                         \
    M(148, TexBufferRange, GrGLTexBufferRangeFn)                                               \
    M(149, TexImage2D, GrGLTexImage2DFn)                                                       \
    M(150, TexParameterf, GrGLTexParameterfFn)                                                 \
    M(151, TexParameterfv, GrGLTexParameterfvFn)                                               \
    M(152, TexParameteri, GrGLTexParameteriFn)                                                 \
    M(153, TexParameteriv, GrGLTexParameterivFn)                                               \
    M(154, TexSubImage2D, GrGLTexSubImage2DFn)                                                 \
    M(155, TexStorage2D, GrGLTexStorage2DFn)                                                   \
    M(156, TextureBarrier, GrGLTextureBarrierFn)                                               \
    M(157, DiscardFramebuffer, GrGLDiscardFramebufferFn)                                       \
    M(158, Uniform1f, GrGLUniform1fFn)                                                         \
    M(159, Uniform1i, GrGLUniform1iFn)                                                         \
    M(160, Uniform1fv, GrGLUniform1fvFn)                                                       \
    M(161, Uniform1iv, GrGLUniform1ivFn)                                                       \
    M(162, Uniform2f, GrGLUniform2fFn)                                                         \
    M(163, Uniform2i, GrGLUniform2iFn)                                                         \
    M(164, Uniform2fv, GrGLUniform2fvFn)                                                       \
    M(165, Uniform2iv, GrGLUniform2ivFn)                                                       \
    M(166, Uniform3f, GrGLUniform3fFn)                                                         \
    M(167, Uniform3i, GrGLUniform3iFn)                                                         \
    M(168, Uniform3fv, GrGLUniform3fvFn)                                                       \
    M(169, Uniform3iv, GrGLUniform3ivFn)                                                       \
    M(170, Uniform4f, GrGLUniform4fFn)                                                         \
    M(171, Uniform4i, GrGLUniform4iFn)                                                         \
    M(172, Uniform4fv, GrGLUniform4fvFn)                                                       \
    M(173, Uniform4iv, GrGLUniform4ivFn)                                                       \
    M(174, UniformMatrix2fv, GrGLUniformMatrix2fvFn)                                           \
    M(175, UniformMatrix3fv, GrGLUniformMatrix3fvFn)                                           \
    M(176, UniformMatrix4fv, GrGLUniformMatrix4fvFn)                                           \
    M(177, UnmapBuffer, GrGLUnmapBufferFn)                                                     \
    M(178, UnmapBufferSubData, GrGLUnmapBufferSubDataFn)                                       \
    M(179, UnmapTexSubImage2D, GrGLUnmapTexSubImage2DFn)                                       \
    M(180, UseProgram, GrGLUseProgramFn)                                                       \
    M(181, VertexAttrib1f, GrGLVertexAttrib1fFn)                                               \
    M(182, VertexAttrib2fv, GrGLVertexAttrib2fvFn)                                             \
    M(183, VertexAttrib3fv, GrGLVertexAttrib3fvFn)                                             \
    M(184, VertexAttrib4fv, GrGLVertexAttrib4fvFn)                                             \
    M(185, VertexAttribDivisor, GrGLVertexAttribDivisorFn)                                     \
    M(186, VertexAttribIPointer, GrGLVertexAttribIPointerFn)                                   \
    M(187, VertexAttribPointer, GrGLVertexAttribPointerFn)                                     \
    M(188, Viewport, GrGLViewportFn)                                                           \
    M(189, FenceSync, GrGLFenceSyncFn)                                                         \
    M(190, IsSync, GrGLIsSyncFn)                                                               \
    M(191, ClientWaitSync, GrGLClientWaitSyncFn)                                               \
    M(192, WaitSync, GrGLWaitSyncFn)                                                           \
    M(193, DeleteSync, GrGLDeleteSyncFn)                                                       \
    M(194, GetInternalformativ, GrGLGetInternalformativFn)                                     \
    M(195, DebugMessageControl, GrGLDebugMessageControlFn)                                     \
    M(196, DebugMessageInsert, GrGLDebugMessageInsertFn)                                       \
    M(197, DebugMessageCallback, GrGLDebugMessageCallbackFn)                                   \
    M(198, GetDebugMessageLog, GrGLGetDebugMessageLogFn)                                       \
    M(199, PushDebugGroup, GrGLPushDebugGroupFn)                                               \
    M(200, PopDebugGroup, GrGLPopDebugGroupFn)                                                 \
    M(201, ObjectLabel, GrGLObjectLabelFn)                                                     \
    M(202, WindowRectangles, GrGLWindowRectanglesFn)                                           \
    M(203, StartTiling, GrGLStartTilingFn)                                                     \
    M(204, EndTiling, GrGLEndTilingFn)

void pack_gl_func_mask(const GrGLInterface::Functions& functions, uint64_t mask[4]) {
    mask[0] = mask[1] = mask[2] = mask[3] = 0;
#define PACK_BIT(IDX, NAME, FN_TYPE) \
    if (functions.f##NAME) { mask[(IDX) / 64] |= (uint64_t{1} << ((IDX) % 64)); }
    SKIA_RS_GL_FUNCTIONS_EACH(PACK_BIT)
#undef PACK_BIT
}

#if !SK_DISABLE_GL_INTERFACE || !SK_DISABLE_GL_ES_INTERFACE
void assign_gl_func(GrGLInterface::Functions* functions, uint16_t id, GrGLFuncPtr ptr) {
    switch (id) {
#define CASE_ASSIGN(IDX, NAME, FN_TYPE) case IDX: functions->f##NAME = (FN_TYPE*)ptr; break;
        SKIA_RS_GL_FUNCTIONS_EACH(CASE_ASSIGN)
#undef CASE_ASSIGN
        default: break;
    }
}

void apply_assembly_plan(GrGLStandard standard,
                         GrGLVersion glVer,
                         const GrGLExtensions& extensions,
                         void* ctx,
                         GrGLGetProc get,
                         GrGLInterface::Functions* functions) {
    std::vector<uint16_t> ids(256);
    std::vector<const char*> names(256);
    size_t count = skia_rs_ganesh_gl_core_plan_interface_assembly(
            static_cast<uint32_t>(standard), glVer, extensions_has_cb, &extensions,
            ids.data(), names.data(), ids.size());
    if (count > ids.size()) {
        ids.resize(count);
        names.resize(count);
        skia_rs_ganesh_gl_core_plan_interface_assembly(
                static_cast<uint32_t>(standard), glVer, extensions_has_cb, &extensions,
                ids.data(), names.data(), count);
    }
    for (size_t i = 0; i < count; ++i) {
        assign_gl_func(functions, ids[i], get(ctx, names[i]));
    }
}

sk_sp<const GrGLInterface> assemble_gl_or_gles(GrGLStandard standard, void* ctx, GrGLGetProc get) {
    auto* getString = reinterpret_cast<GrGLGetStringFn*>(get(ctx, "glGetString"));
    auto* getIntegerv = reinterpret_cast<GrGLGetIntegervFn*>(get(ctx, "glGetIntegerv"));
    if (!getString || (standard == kGL_GrGLStandard && !getIntegerv)) {
        return nullptr;
    }
    GrGLVersion glVer =
            GrGLGetVersionFromString(reinterpret_cast<const char*>(getString(GR_GL_VERSION)));
    if (!skia_rs_ganesh_gl_core_is_valid_assemble_version(static_cast<uint32_t>(standard), glVer)) {
        return nullptr;
    }
    auto* getStringi = reinterpret_cast<GrGLGetStringiFn*>(get(ctx, "glGetStringi"));
    GrEGLQueryStringFn* queryString;
    GrEGLDisplay display;
    GrGetEGLQueryAndDisplay(&queryString, &display, ctx, get);
    GrGLExtensions extensions;
    if (!extensions.init(standard, getString, getStringi, getIntegerv, queryString, display)) {
        return nullptr;
    }
    sk_sp<GrGLInterface> iface(new GrGLInterface());
    apply_assembly_plan(standard, glVer, extensions, ctx, get, &iface->fFunctions);
    if (standard == kGLES_GrGLStandard &&
        skia_rs_ganesh_gl_core_should_remove_khr_debug_on_gles(
                extensions.has("GL_KHR_debug"),
                static_cast<bool>(iface->fFunctions.fDebugMessageControl))) {
        extensions.remove("GL_KHR_debug");
    }
    iface->fStandard = standard;
    iface->fExtensions.swap(&extensions);
    return iface;
}
#endif  // !SK_DISABLE_GL_INTERFACE || !SK_DISABLE_GL_ES_INTERFACE

}  // namespace

void GrGetEGLQueryAndDisplay(GrEGLQueryStringFn** queryString,
                             GrEGLDisplay* display,
                             void* ctx,
                             GrGLGetProc get) {
    *queryString = reinterpret_cast<GrEGLQueryStringFn*>(get(ctx, "eglQueryString"));
    *display = GR_EGL_NO_DISPLAY;
    if (*queryString) {
        auto* getCurrentDisplay =
                reinterpret_cast<GrEGLGetCurrentDisplayFn*>(get(ctx, "eglGetCurrentDisplay"));
        if (getCurrentDisplay) {
            *display = getCurrentDisplay();
        } else {
            *queryString = nullptr;
        }
    }
}

sk_sp<const GrGLInterface> GrGLMakeAssembledInterface(void* ctx, GrGLGetProc get) {
    auto* getString = reinterpret_cast<GrGLGetStringFn*>(get(ctx, "glGetString"));
    if (!getString) {
        return nullptr;
    }
    const char* verStr = reinterpret_cast<const char*>(getString(GR_GL_VERSION));
    if (!verStr) {
        return nullptr;
    }
    GrGLStandard standard = static_cast<GrGLStandard>(
            skia_rs_ganesh_gl_core_select_assembled_standard(verStr));
    sk_ignore_unused_variable(standard);
    if (GR_IS_GR_GL_ES(standard)) {
        return GrGLMakeAssembledGLESInterface(ctx, get);
    } else if (GR_IS_GR_GL(standard)) {
        return GrGLMakeAssembledGLInterface(ctx, get);
    } else if (GR_IS_GR_WEBGL(standard)) {
        return GrGLMakeAssembledWebGLInterface(ctx, get);
    }
    return nullptr;
}

const GrGLInterface* GrGLAssembleInterface(void* ctx, GrGLGetProc get) {
    return GrGLMakeAssembledInterface(ctx, get).release();
}

sk_sp<const GrGLInterface> GrGLMakeAssembledGLInterface(void* ctx, GrGLGetProc get) {
#if SK_DISABLE_GL_INTERFACE
    return nullptr;
#else
    return assemble_gl_or_gles(kGL_GrGLStandard, ctx, get);
#endif
}

sk_sp<const GrGLInterface> GrGLMakeAssembledGLESInterface(void* ctx, GrGLGetProc get) {
#if SK_DISABLE_GL_ES_INTERFACE
    return nullptr;
#else
    return assemble_gl_or_gles(kGLES_GrGLStandard, ctx, get);
#endif
}

#if SK_DISABLE_WEBGL_INTERFACE || !defined(__EMSCRIPTEN__)
sk_sp<const GrGLInterface> GrGLMakeAssembledWebGLInterface(void* ctx, GrGLGetProc get) {
    return nullptr;
}
#else
#include <webgl/webgl1.h>
#include <webgl/webgl1_ext.h>
#include <webgl/webgl2.h>
#include <webgl/webgl2_ext.h>

namespace {

void assign_webgl_emscripten_func(GrGLInterface::Functions* functions, const char* name) {
#define ASSIGN_WEBGL(F)                      \
    if (std::strcmp(name, "gl" #F) == 0) {   \
        functions->f##F = emscripten_gl##F;  \
        return;                              \
    }
#define ASSIGN_WEBGL_SUFFIX(F, S)               \
    if (std::strcmp(name, "gl" #F #S) == 0) {   \
        functions->f##F = emscripten_gl##F##S;  \
        return;                                 \
    }
    // Core base WebGL 1.0 functions (matches `plan_webgl_interface_assembly`).
    ASSIGN_WEBGL(ActiveTexture)
    ASSIGN_WEBGL(AttachShader)
    ASSIGN_WEBGL(BindAttribLocation)
    ASSIGN_WEBGL(BindBuffer)
    ASSIGN_WEBGL(BindTexture)
    ASSIGN_WEBGL(BlendColor)
    ASSIGN_WEBGL(BlendEquation)
    ASSIGN_WEBGL(BlendFunc)
    ASSIGN_WEBGL(BufferData)
    ASSIGN_WEBGL(BufferSubData)
    ASSIGN_WEBGL(Clear)
    ASSIGN_WEBGL(ClearColor)
    ASSIGN_WEBGL(ClearStencil)
    ASSIGN_WEBGL(ColorMask)
    ASSIGN_WEBGL(CompileShader)
    ASSIGN_WEBGL(CompressedTexImage2D)
    ASSIGN_WEBGL(CompressedTexSubImage2D)
    ASSIGN_WEBGL(CopyTexSubImage2D)
    ASSIGN_WEBGL(CreateProgram)
    ASSIGN_WEBGL(CreateShader)
    ASSIGN_WEBGL(CullFace)
    ASSIGN_WEBGL(DeleteBuffers)
    ASSIGN_WEBGL(DeleteProgram)
    ASSIGN_WEBGL(DeleteShader)
    ASSIGN_WEBGL(DeleteTextures)
    ASSIGN_WEBGL(DepthMask)
    ASSIGN_WEBGL(Disable)
    ASSIGN_WEBGL(DisableVertexAttribArray)
    ASSIGN_WEBGL(DrawArrays)
    ASSIGN_WEBGL(DrawElements)
    ASSIGN_WEBGL(Enable)
    ASSIGN_WEBGL(EnableVertexAttribArray)
    ASSIGN_WEBGL(Finish)
    ASSIGN_WEBGL(Flush)
    ASSIGN_WEBGL(FrontFace)
    ASSIGN_WEBGL(GenBuffers)
    ASSIGN_WEBGL(GenTextures)
    ASSIGN_WEBGL(GetBufferParameteriv)
    ASSIGN_WEBGL(GetError)
    ASSIGN_WEBGL(GetFloatv)
    ASSIGN_WEBGL(GetIntegerv)
    ASSIGN_WEBGL(GetProgramInfoLog)
    ASSIGN_WEBGL(GetProgramiv)
    ASSIGN_WEBGL(GetShaderInfoLog)
    ASSIGN_WEBGL(GetShaderiv)
    ASSIGN_WEBGL(GetString)
    ASSIGN_WEBGL(GetUniformLocation)
    ASSIGN_WEBGL(IsTexture)
    ASSIGN_WEBGL(LineWidth)
    ASSIGN_WEBGL(LinkProgram)
    ASSIGN_WEBGL(PixelStorei)
    ASSIGN_WEBGL(ReadPixels)
    ASSIGN_WEBGL(Scissor)
    ASSIGN_WEBGL(ShaderSource)
    ASSIGN_WEBGL(StencilFunc)
    ASSIGN_WEBGL(StencilFuncSeparate)
    ASSIGN_WEBGL(StencilMask)
    ASSIGN_WEBGL(StencilMaskSeparate)
    ASSIGN_WEBGL(StencilOp)
    ASSIGN_WEBGL(StencilOpSeparate)
    ASSIGN_WEBGL(TexImage2D)
    ASSIGN_WEBGL(TexParameterf)
    ASSIGN_WEBGL(TexParameterfv)
    ASSIGN_WEBGL(TexParameteri)
    ASSIGN_WEBGL(TexParameteriv)
    ASSIGN_WEBGL(TexSubImage2D)
    ASSIGN_WEBGL(Uniform1f)
    ASSIGN_WEBGL(Uniform1fv)
    ASSIGN_WEBGL(Uniform1i)
    ASSIGN_WEBGL(Uniform1iv)
    ASSIGN_WEBGL(Uniform2f)
    ASSIGN_WEBGL(Uniform2fv)
    ASSIGN_WEBGL(Uniform2i)
    ASSIGN_WEBGL(Uniform2iv)
    ASSIGN_WEBGL(Uniform3f)
    ASSIGN_WEBGL(Uniform3fv)
    ASSIGN_WEBGL(Uniform3i)
    ASSIGN_WEBGL(Uniform3iv)
    ASSIGN_WEBGL(Uniform4f)
    ASSIGN_WEBGL(Uniform4fv)
    ASSIGN_WEBGL(Uniform4i)
    ASSIGN_WEBGL(Uniform4iv)
    ASSIGN_WEBGL(UniformMatrix2fv)
    ASSIGN_WEBGL(UniformMatrix3fv)
    ASSIGN_WEBGL(UniformMatrix4fv)
    ASSIGN_WEBGL(UseProgram)
    ASSIGN_WEBGL(VertexAttrib1f)
    ASSIGN_WEBGL(VertexAttrib2fv)
    ASSIGN_WEBGL(VertexAttrib3fv)
    ASSIGN_WEBGL(VertexAttrib4fv)
    ASSIGN_WEBGL(VertexAttribPointer)
    ASSIGN_WEBGL(Viewport)

    // Core FBO functions.
    ASSIGN_WEBGL(BindFramebuffer)
    ASSIGN_WEBGL(BindRenderbuffer)
    ASSIGN_WEBGL(CheckFramebufferStatus)
    ASSIGN_WEBGL(DeleteFramebuffers)
    ASSIGN_WEBGL(DeleteRenderbuffers)
    ASSIGN_WEBGL(FramebufferRenderbuffer)
    ASSIGN_WEBGL(FramebufferTexture2D)
    ASSIGN_WEBGL(GenFramebuffers)
    ASSIGN_WEBGL(GenRenderbuffers)
    ASSIGN_WEBGL(GenerateMipmap)
    ASSIGN_WEBGL(GetFramebufferAttachmentParameteriv)
    ASSIGN_WEBGL(GetRenderbufferParameteriv)
    ASSIGN_WEBGL(RenderbufferStorage)

    // WebGL 2.0 + extension functions.
    ASSIGN_WEBGL(GetStringi)
    ASSIGN_WEBGL(BindVertexArray)
    ASSIGN_WEBGL(DeleteVertexArrays)
    ASSIGN_WEBGL(GenVertexArrays)
    ASSIGN_WEBGL_SUFFIX(BindVertexArray, OES)
    ASSIGN_WEBGL_SUFFIX(DeleteVertexArrays, OES)
    ASSIGN_WEBGL_SUFFIX(GenVertexArrays, OES)
    ASSIGN_WEBGL(DrawArraysInstanced)
    ASSIGN_WEBGL(DrawElementsInstanced)
    ASSIGN_WEBGL_SUFFIX(DrawArraysInstancedBaseInstance, WEBGL)
    ASSIGN_WEBGL_SUFFIX(DrawElementsInstancedBaseVertexBaseInstance, WEBGL)
    ASSIGN_WEBGL(DrawBuffers)
    ASSIGN_WEBGL(ReadBuffer)
    ASSIGN_WEBGL_SUFFIX(MultiDrawArraysInstancedBaseInstance, WEBGL)
    ASSIGN_WEBGL_SUFFIX(MultiDrawElementsInstancedBaseVertexBaseInstance, WEBGL)
    ASSIGN_WEBGL(DrawRangeElements)
    ASSIGN_WEBGL(TexStorage2D)
    ASSIGN_WEBGL(VertexAttribDivisor)
    ASSIGN_WEBGL(VertexAttribIPointer)
    ASSIGN_WEBGL(BlitFramebuffer)
    ASSIGN_WEBGL(RenderbufferStorageMultisample)
    ASSIGN_WEBGL(CopyBufferSubData)
    ASSIGN_WEBGL(ClientWaitSync)
    ASSIGN_WEBGL(DeleteSync)
    ASSIGN_WEBGL(FenceSync)
    ASSIGN_WEBGL(IsSync)
    ASSIGN_WEBGL(WaitSync)
    ASSIGN_WEBGL(BindSampler)
    ASSIGN_WEBGL(DeleteSamplers)
    ASSIGN_WEBGL(GenSamplers)
    ASSIGN_WEBGL(SamplerParameterf)
    ASSIGN_WEBGL(SamplerParameteri)
    ASSIGN_WEBGL(SamplerParameteriv)
    ASSIGN_WEBGL(BeginQuery)
    ASSIGN_WEBGL(DeleteQueries)
    ASSIGN_WEBGL(EndQuery)
    ASSIGN_WEBGL(GenQueries)
    ASSIGN_WEBGL(GetQueryObjectuiv)
    ASSIGN_WEBGL(GetQueryiv)
    ASSIGN_WEBGL_SUFFIX(BeginQuery, EXT)
    ASSIGN_WEBGL_SUFFIX(DeleteQueries, EXT)
    ASSIGN_WEBGL_SUFFIX(EndQuery, EXT)
    ASSIGN_WEBGL_SUFFIX(GenQueries, EXT)
    ASSIGN_WEBGL_SUFFIX(GetQueryObjectuiv, EXT)
    ASSIGN_WEBGL_SUFFIX(GetQueryiv, EXT)
    ASSIGN_WEBGL_SUFFIX(QueryCounter, EXT)
    ASSIGN_WEBGL_SUFFIX(GetQueryObjecti64v, EXT)
    ASSIGN_WEBGL_SUFFIX(GetQueryObjectui64v, EXT)
    ASSIGN_WEBGL(InvalidateFramebuffer)
    ASSIGN_WEBGL(InvalidateSubFramebuffer)
    ASSIGN_WEBGL(GetShaderPrecisionFormat)
#undef ASSIGN_WEBGL
#undef ASSIGN_WEBGL_SUFFIX
}

}  // namespace

sk_sp<const GrGLInterface> GrGLMakeAssembledWebGLInterface(void* /*ctx*/, GrGLGetProc /*get*/) {
    GrGLVersion glVer = GrGLGetVersionFromString(
            reinterpret_cast<const char*>(glGetString(GR_GL_VERSION)));
    if (!skia_rs_ganesh_gl_core_is_valid_assemble_version(
                static_cast<uint32_t>(kWebGL_GrGLStandard), glVer)) {
        return nullptr;
    }
    GrGLExtensions extensions;
    if (!extensions.init(kWebGL_GrGLStandard, glGetString, glGetStringi, glGetIntegerv)) {
        return nullptr;
    }
    sk_sp<GrGLInterface> iface(new GrGLInterface);
    std::vector<uint16_t> ids(256);
    std::vector<const char*> names(256);
    size_t count = skia_rs_ganesh_gl_core_plan_interface_assembly(
            static_cast<uint32_t>(kWebGL_GrGLStandard), glVer, extensions_has_cb, &extensions,
            ids.data(), names.data(), ids.size());
    if (count > ids.size()) {
        ids.resize(count);
        names.resize(count);
        skia_rs_ganesh_gl_core_plan_interface_assembly(
                static_cast<uint32_t>(kWebGL_GrGLStandard), glVer, extensions_has_cb, &extensions,
                ids.data(), names.data(), count);
    }
    for (size_t i = 0; i < count; ++i) {
        assign_webgl_emscripten_func(&iface->fFunctions, names[i]);
    }
    iface->fStandard = kWebGL_GrGLStandard;
    iface->fExtensions.swap(&extensions);
    return iface;
}
#endif

GrGLInterface::GrGLInterface() { fStandard = kNone_GrGLStandard; }

#if GR_GL_CHECK_ERROR
GrGLenum GrGLInterface::checkError(const char* location, const char* call) const {
    GrGLenum error = fFunctions.fGetError();
    if (error != GR_GL_NO_ERROR && !fSuppressErrorLogging) {
        SkDebugf("---- glGetError 0x%x(%s)", error, skia_rs_ganesh_gl_core_error_string(error));
        if (location) { SkDebugf(" at\n\t%s", location); }
        if (call) { SkDebugf("\n\t\t%s", call); }
        SkDebugf("\n");
        if (error == GR_GL_OUT_OF_MEMORY) { fOOMed = true; }
    }
    return error;
}
bool GrGLInterface::checkAndResetOOMed() const {
    bool was = fOOMed;
    fOOMed = false;
    return was;
}
void GrGLInterface::suppressErrorLogging() { fSuppressErrorLogging = true; }
#endif

bool GrGLInterface::validate() const {
    if (kNone_GrGLStandard == fStandard || !fExtensions.isInitialized()) {
        SkDEBUGF("%s:%d GrGLInterface::validate() failed.\n", __FILE__, __LINE__);
        return false;
    }
    GrGLVersion glVer = GrGLGetVersion(this);
    if (GR_GL_INVALID_VER == glVer) {
        SkDEBUGF("%s:%d GrGLInterface::validate() failed.\n", __FILE__, __LINE__);
        return false;
    }
    uint64_t presentMask[4];
    pack_gl_func_mask(fFunctions, presentMask);
    GrGLStandard effectiveStd = fStandard;
#if SK_ASSUME_GL_ES
    effectiveStd = kGLES_GrGLStandard;
#elif SK_ASSUME_GL
    effectiveStd = kGL_GrGLStandard;
#elif SK_ASSUME_WEBGL
    effectiveStd = kWebGL_GrGLStandard;
#endif
    if (!skia_rs_ganesh_gl_core_validate_interface(
                static_cast<uint32_t>(effectiveStd), fExtensions.isInitialized(), glVer,
                extensions_has_cb, &fExtensions, presentMask)) {
        SkDEBUGF("%s:%d GrGLInterface::validate() failed.\n", __FILE__, __LINE__);
        return false;
    }
    return true;
}

#if defined(GPU_TEST_UTILS)
void GrGLInterface::abandon() const {
    const_cast<GrGLInterface*>(this)->fFunctions = GrGLInterface::Functions();
}
#endif
