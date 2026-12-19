/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for Ganesh GL GPU, OpsRenderPass & DirectContext
// (`skia-rs-ganesh-gl-gpu` + direct `GrGLInterface::fFunctions` dispatch).

#include "include/core/SkAlphaType.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkContext.h"
#include "include/core/SkData.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrDriverBugWorkarounds.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/gl/GrGLConfig.h"
#include "include/gpu/ganesh/gl/GrGLDirectContext.h"
#include "include/gpu/ganesh/gl/GrGLFunctions.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/GrGLTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMath.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkContextPriv.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/SkRenderEngineAbortf.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAttachment.h"
#include "src/gpu/ganesh/GrBackendSurfacePriv.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrContextThreadSafeProxyPriv.h"
#include "src/gpu/ganesh/GrCpuBuffer.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawIndirectCommand.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrScissorState.h"
#include "src/gpu/ganesh/GrSemaphore.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrStagingBufferManager.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/GrWindowRectangles.h"
#include "src/gpu/ganesh/SkGaneshGPUContextAdapter.h"
#include "src/gpu/ganesh/gl/GrGLAttachment.h"
#include "src/gpu/ganesh/gl/GrGLBackendSurfacePriv.h"
#include "src/gpu/ganesh/gl/GrGLBuffer.h"
#include "src/gpu/ganesh/gl/GrGLCaps.h"
#include "src/gpu/ganesh/gl/GrGLDefines.h"
#include "src/gpu/ganesh/gl/GrGLGpu.h"
#include "src/gpu/ganesh/gl/GrGLOpsRenderPass.h"
#include "src/gpu/ganesh/gl/GrGLProgram.h"
#include "src/gpu/ganesh/gl/GrGLRenderTarget.h"
#include "src/gpu/ganesh/gl/GrGLSemaphore.h"
#include "src/gpu/ganesh/gl/GrGLTextureRenderTarget.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"
#include "src/gpu/ganesh/gl/GrGLVertexArray.h"
#include "src/gpu/ganesh/gl/builders/GrGLShaderStringBuilder.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_gl_gpu.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLProgram.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <type_traits>
#include <utility>

#if defined(__EMSCRIPTEN__)
#include <emscripten/version.h>
#endif

#if defined(GPU_TEST_UTILS)
#include "src/core/SkRandom.h"
#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
#include <sanitizer/lsan_interface.h>
#endif
#endif

#ifdef SK_ENABLE_DUMP_GPU
#include "src/utils/SkJSONWriter.h"
#endif

using namespace skia_private;

// ============================================================================
// 0. Direct `GrGLInterface::fFunctions` Thunk Table for Rust `GlGpuExecutor`
// ============================================================================

namespace {

inline SkiaRsGlIRect to_rs_irect(const SkIRect& r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}
inline SkIRect from_rs_irect(const SkiaRsGlIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}
inline GrNativeRect from_rs_native_rect(const SkiaRsGlNativeRect& r) {
    return GrNativeRect{r.x, r.y, r.width, r.height};
}

inline void maybe_check_gl_err(const GrGLInterface* iface) {
#if GR_GL_CHECK_ERROR
    if (gCheckErrorGL) SK_UNLIKELY {
        GrGLCheckErr(iface, "", "");
    }
#else
    (void)iface;
#endif
}

template <auto MemPtr, bool CheckErr = true>
struct GlThunk;

template <typename R, typename... Args,
          GrGLFunction<R(Args...)> GrGLInterface::Functions::*MemPtr, bool CheckErr>
struct GlThunk<MemPtr, CheckErr> {
    static R call(const void* raw, Args... args) {
        const auto* iface = static_cast<const GrGLInterface*>(raw);
        if constexpr (std::is_void_v<R>) {
            (iface->fFunctions.*MemPtr)(args...);
            if constexpr (CheckErr) {
                maybe_check_gl_err(iface);
            }
        } else {
            R ret = (iface->fFunctions.*MemPtr)(args...);
            if constexpr (CheckErr) {
                maybe_check_gl_err(iface);
            }
            return ret;
        }
    }
};

void gl_shader_source_thunk(const void* raw, uint32_t s, int32_t cnt,
                            const void* strs, const int32_t* lens) {
    const auto* iface = static_cast<const GrGLInterface*>(raw);
    iface->fFunctions.fShaderSource(s, cnt, static_cast<const char* const*>(strs), lens);
    maybe_check_gl_err(iface);
}

void gl_multi_draw_elements_bvbi_thunk(const void* raw, uint32_t mode, const int32_t* counts,
                                       uint32_t ty, const void* indices,
                                       const int32_t* instCounts, const int32_t* baseVerts,
                                       const uint32_t* baseInsts, int32_t drawCnt) {
    const auto* iface = static_cast<const GrGLInterface*>(raw);
    iface->fFunctions.fMultiDrawElementsInstancedBaseVertexBaseInstance(
            mode, counts, ty, static_cast<const void* const*>(indices),
            instCounts, baseVerts, baseInsts, drawCnt);
    maybe_check_gl_err(iface);
}

void* gl_fence_sync_thunk(const void* raw, uint32_t cond, uint32_t flags) {
    const auto* iface = static_cast<const GrGLInterface*>(raw);
    GrGLsync s = iface->fFunctions.fFenceSync(cond, flags);
    maybe_check_gl_err(iface);
    return static_cast<void*>(s);
}

uint32_t gl_client_wait_sync_thunk(const void* raw, void* sync, uint32_t flags, uint64_t timeout) {
    const auto* iface = static_cast<const GrGLInterface*>(raw);
    GrGLsync s = static_cast<GrGLsync>(sync);
#if defined(__EMSCRIPTEN__) && (__EMSCRIPTEN_major__ < 5)
    GrGLenum res = iface->fFunctions.fClientWaitSync(
            s, flags, static_cast<GrGLint>(timeout & 0xFFFFFFFFull),
            static_cast<GrGLint>(timeout >> 32));
#else
    GrGLenum res = iface->fFunctions.fClientWaitSync(s, flags, timeout);
#endif
    maybe_check_gl_err(iface);
    return res;
}

void gl_wait_sync_thunk(const void* raw, void* sync, uint32_t flags, uint64_t timeout) {
    const auto* iface = static_cast<const GrGLInterface*>(raw);
    GrGLsync s = static_cast<GrGLsync>(sync);
#if defined(__EMSCRIPTEN__) && (__EMSCRIPTEN_major__ < 5)
    iface->fFunctions.fWaitSync(
            s, flags, static_cast<GrGLuint>(timeout & 0xFFFFFFFFull),
            static_cast<GrGLuint>(timeout >> 32));
#else
    iface->fFunctions.fWaitSync(s, flags, timeout);
#endif
    maybe_check_gl_err(iface);
}

void gl_delete_sync_thunk(const void* raw, void* sync) {
    const auto* iface = static_cast<const GrGLInterface*>(raw);
    iface->fFunctions.fDeleteSync(static_cast<GrGLsync>(sync));
    maybe_check_gl_err(iface);
}

#define GL_T(fn) &GlThunk<&GrGLInterface::Functions::fn, true>::call
#define GL_TN(fn) &GlThunk<&GrGLInterface::Functions::fn, false>::call

static constexpr SkiaRsGlProcs kGlProcs = {
    GL_T(fActiveTexture), GL_T(fBindTexture), GL_T(fTexParameteri), GL_T(fTexParameterf),
    GL_T(fTexParameterfv), GL_T(fTexParameteriv), GL_T(fTexImage2D), GL_TN(fTexImage2D),
    GL_T(fTexStorage2D), GL_TN(fTexStorage2D), GL_T(fTexSubImage2D),
    GL_T(fCompressedTexImage2D), GL_TN(fCompressedTexImage2D),
    GL_T(fCompressedTexSubImage2D), GL_TN(fCompressedTexSubImage2D),
    GL_T(fCopyTexSubImage2D), GL_T(fClearTexImage), GL_T(fGenerateMipmap),
    GL_T(fGenTextures), GL_T(fDeleteTextures), GL_T(fIsTexture),
    GL_T(fPixelStorei), GL_T(fReadPixels), GL_T(fViewport), GL_T(fScissor),
    GL_T(fWindowRectangles), GL_T(fEnable), GL_T(fDisable),
    GL_T(fBlendEquation), GL_T(fBlendFunc), GL_T(fBlendColor),
    GL_T(fColorMask), GL_T(fDepthMask), GL_T(fFrontFace), GL_T(fLineWidth), GL_T(fPolygonMode),
    GL_T(fStencilFunc), GL_T(fStencilFuncSeparate), GL_T(fStencilMask), GL_T(fStencilMaskSeparate),
    GL_T(fStencilOp), GL_T(fStencilOpSeparate),
    GL_T(fGenFramebuffers), GL_T(fDeleteFramebuffers), GL_T(fBindFramebuffer),
    GL_T(fFramebufferTexture2D), GL_T(fFramebufferTexture2DMultisample), GL_T(fFramebufferRenderbuffer),
    GL_T(fCheckFramebufferStatus), GL_T(fBlitFramebuffer), GL_T(fResolveMultisampleFramebuffer),
    GL_T(fInvalidateFramebuffer), GL_T(fDiscardFramebuffer), GL_T(fStartTiling), GL_T(fEndTiling),
    GL_T(fClear), GL_T(fClearColor), GL_T(fClearStencil),
    GL_T(fGenRenderbuffers), GL_T(fDeleteRenderbuffers), GL_T(fBindRenderbuffer),
    GL_T(fRenderbufferStorage), GL_TN(fRenderbufferStorage),
    GL_T(fRenderbufferStorageMultisample), GL_TN(fRenderbufferStorageMultisample),
    GL_T(fRenderbufferStorageMultisampleES2APPLE), GL_TN(fRenderbufferStorageMultisampleES2APPLE),
    GL_T(fRenderbufferStorageMultisampleES2EXT), GL_TN(fRenderbufferStorageMultisampleES2EXT),
    GL_T(fGenBuffers), GL_T(fDeleteBuffers), GL_T(fBindBuffer),
    GL_T(fBufferData), GL_TN(fBufferData), GL_T(fBufferSubData), GL_T(fCopyBufferSubData),
    GL_T(fInvalidateBufferData), GL_T(fMapBuffer), GL_T(fMapBufferRange), GL_T(fMapBufferSubData),
    GL_T(fUnmapBuffer), GL_T(fUnmapBufferSubData),
    GL_T(fEnableVertexAttribArray), GL_T(fDisableVertexAttribArray),
    GL_T(fVertexAttribPointer), GL_T(fVertexAttribIPointer), GL_T(fVertexAttribDivisor),
    GL_T(fDrawArrays), GL_T(fDrawElements), GL_T(fDrawRangeElements),
    GL_T(fDrawArraysInstanced), GL_T(fDrawElementsInstanced),
    GL_T(fDrawArraysInstancedBaseInstance), GL_T(fDrawElementsInstancedBaseVertexBaseInstance),
    GL_T(fDrawArraysIndirect), GL_T(fDrawElementsIndirect),
    GL_T(fMultiDrawArraysIndirect), GL_T(fMultiDrawElementsIndirect),
    GL_T(fMultiDrawArraysInstancedBaseInstance), &gl_multi_draw_elements_bvbi_thunk,
    GL_T(fUseProgram), GL_T(fCreateProgram), GL_T(fDeleteProgram), GL_T(fLinkProgram),
    GL_T(fGetProgramiv), GL_T(fGetProgramInfoLog), GL_T(fGetProgramBinary),
    GL_T(fProgramBinary), GL_T(fProgramParameteri),
    GL_T(fBindAttribLocation), GL_T(fBindFragDataLocation), GL_T(fBindFragDataLocationIndexed),
    GL_T(fBindUniformLocation), GL_T(fGetUniformLocation),
    GL_T(fCreateShader), &gl_shader_source_thunk, GL_T(fCompileShader),
    GL_T(fGetShaderiv), GL_T(fGetShaderInfoLog), GL_T(fAttachShader), GL_T(fDeleteShader),
    GL_T(fUniform1i), GL_T(fUniform1iv), GL_T(fUniform1f), GL_T(fUniform1fv),
    GL_T(fUniform2i), GL_T(fUniform2iv), GL_T(fUniform2f), GL_T(fUniform2fv),
    GL_T(fUniform3i), GL_T(fUniform3iv), GL_T(fUniform3f), GL_T(fUniform3fv),
    GL_T(fUniform4i), GL_T(fUniform4iv), GL_T(fUniform4f), GL_T(fUniform4fv),
    GL_T(fUniformMatrix2fv), GL_T(fUniformMatrix3fv), GL_T(fUniformMatrix4fv),
    GL_T(fGenSamplers), GL_T(fDeleteSamplers), GL_T(fBindSampler),
    GL_T(fSamplerParameteri), GL_T(fSamplerParameterf),
    GL_T(fTextureBarrier), GL_T(fBlendBarrier), GL_T(fFlush), GL_T(fFinish),
    GL_TN(fGetError), GL_T(fGetIntegerv),
    &gl_fence_sync_thunk, &gl_client_wait_sync_thunk, &gl_wait_sync_thunk, &gl_delete_sync_thunk,
    GL_T(fGenFences), GL_T(fSetFence), GL_T(fTestFence), GL_T(fDeleteFences),
    GL_T(fGenQueries), GL_T(fDeleteQueries), GL_T(fBeginQuery), GL_T(fEndQuery),
    GL_T(fGetQueryObjectuiv), GL_T(fGetQueryObjectui64v), GL_T(fObjectLabel),
};

#undef GL_T
#undef GL_TN

bool check_iface_oom(const void* raw) {
#if GR_GL_CHECK_ERROR
    return static_cast<const GrGLInterface*>(raw)->checkAndResetOOMed();
#else
    (void)raw;
    return false;
#endif
}

SkiaRsGlCapsConfig build_caps_config(const GrGLContext& ctx) {
    const GrGLCaps& c = *ctx.caps();
    const auto& w = c.workarounds();
#if defined(SK_DEBUG)
    constexpr bool kIsDebug = true;
#else
    constexpr bool kIsDebug = false;
#endif
#if defined(__has_feature)
    constexpr bool kIsTsan = __has_feature(thread_sanitizer);
#else
    constexpr bool kIsTsan = false;
#endif
    return {
        static_cast<uint32_t>(ctx.standard()), static_cast<uint32_t>(ctx.vendor()),
        c.shaderCaps()->fMaxFragmentSamplers, c.maxVertexAttributes(), c.maxWindowRectangles(),
        c.maxTextureMaxAnisotropy(),
        static_cast<uint32_t>(c.msFBOType()), static_cast<uint32_t>(c.invalidateFBType()),
        static_cast<uint32_t>(c.invalidateBufferType()), static_cast<uint32_t>(c.mapBufferType()),
        static_cast<uint32_t>(c.transferBufferType()), static_cast<uint32_t>(c.fenceType()),
        static_cast<uint32_t>(c.timerQueryType()), static_cast<uint32_t>(c.multiDrawType()),
        static_cast<uint32_t>(c.regenerateMipmapType()),
        c.maxInstancesPerDrawWithoutCrashing(INT32_MAX), kIsDebug, kIsTsan,
        c.isCoreProfile(), c.imagingSupport(), c.vertexArrayObjectSupport(), c.debugSupport(),
        c.fbFetchRequiresEnablePerSample(), c.clientCanDisableMultisample(),
        c.writePixelsRowBytesSupport(), c.transferPixelsToRowBytesSupport(),
        c.readPixelsRowBytesSupport(), c.packFlipYSupport(), c.mipmapSupport(),
        c.mipmapLevelControlSupport(), c.mipmapLodControlSupport(), c.clampToBorderSupport(),
        c.anisoSupport(), c.textureSwizzleSupport(), c.useSamplerObjects(),
        c.tiledRenderingSupport(), c.srgbWriteControl(), c.conservativeRasterSupport(),
        c.wireframeSupport(), c.wireframeMode(), c.skipErrorChecks(), c.drawInstancedSupport(),
        c.drawRangeElementsSupport(), c.baseVertexBaseInstanceSupport(), c.usePrimitiveRestart(),
        c.textureUsageSupport(), c.supportsProtectedContent(), c.clearTextureSupport(),
        c.performColorClearsAsDraws(), c.fenceSyncSupport(),
        c.canFormatBeFBOColorAttachment(GrGLFormat::kRGBA8), c.bindFragDataLocationSupport(),
        c.bindUniformLocationSupport(), c.programBinarySupport(), c.programParameterSupport(),
        c.usesImplicitMSAAResolve(), c.usesMSAARenderBuffers(),
        c.framebufferResolvesMustBeFullSize(), c.canResolveSingleToMSAA(),
        c.clearToBoundaryValuesIsBroken(), c.drawArraysBaseVertexIsBroken(),
        c.requiresCullFaceEnableDisableWhenDrawingLinesAfterNonLines(),
        c.dontSetBaseOrMaxLevelForExternalTextures(), c.neverDisableColorWrites(),
        c.mustSetAnyTexParameterToEnableMipmapping(),
        c.mustResetBlendFuncBetweenDualSourceAndDisable(),
        c.bindTexture0WhenChangingTextureFBOMultisampleCount(),
        c.rebindColorAttachmentAfterCheckFramebufferStatus(),
        c.bindDefaultFramebufferOnPresent(), c.flushBeforeWritePixels(),
        w.flush_queries_before_deleting_or_unbinding_fbo,
        w.unbind_attachments_on_bound_render_fbo_delete,
        w.ensure_previous_framebuffer_not_deleted,
    };
}

inline GrGLTextureParameters::SamplerOverriddenState from_rs_sampler_state(
        const SkiaRsGlSamplerState& s) {
    GrGLTextureParameters::SamplerOverriddenState out;
    out.fMinFilter = s.min_filter;
    out.fMagFilter = s.mag_filter;
    out.fWrapS = s.wrap_s;
    out.fWrapT = s.wrap_t;
    out.fMinLOD = s.min_lod;
    out.fMaxLOD = s.max_lod;
    out.fMaxAniso = s.max_aniso;
    out.fBorderColorInvalid = s.border_color_invalid;
    return out;
}

inline SkiaRsGlSamplerState to_rs_sampler_state(
        const GrGLTextureParameters::SamplerOverriddenState& s) {
    return {s.fMinFilter, s.fMagFilter, s.fWrapS, s.fWrapT,
            s.fMinLOD, s.fMaxLOD, s.fMaxAniso, s.fBorderColorInvalid};
}

void reset_mipmap_levels_if_needed(GrGLGpu* gpu, GrGLTextureParameters* params,
                                   GrGLenum target, int maxLevel) {
    GrGLTextureParameters::NonsamplerState ns = params->nonsamplerState();
    if (params->nonsamplerState().fBaseMipMapLevel != 0) {
        skia_rs_gl_tex_parameteri(gpu->rustGl(), target, GR_GL_TEXTURE_BASE_LEVEL, 0);
        ns.fBaseMipMapLevel = 0;
    }
    if (params->nonsamplerState().fMaxMipmapLevel != maxLevel) {
        skia_rs_gl_tex_parameteri(gpu->rustGl(), target, GR_GL_TEXTURE_MAX_LEVEL, maxLevel);
        ns.fBaseMipMapLevel = maxLevel;
    }
    params->set(nullptr, ns, skia_rs_gl_reset_timestamp(gpu->rustGl()));
}

}  // namespace

const SkiaRsGlProcs* GrGLGpu::GlobalProcs() { return &kGlProcs; }

// ============================================================================
// 1. GrGLDirectContext
// ============================================================================

namespace GrDirectContexts {

sk_sp<GrDirectContext> MakeGL(sk_sp<const GrGLInterface> glInterface) {
    return MakeGL(std::move(glInterface), GrContextOptions{});
}

#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
sk_sp<GrDirectContext> MakeGL(const GrContextOptions& options) { return MakeGL(nullptr, options); }
sk_sp<GrDirectContext> MakeGL() { return MakeGL(nullptr, GrContextOptions{}); }
#endif

#if defined(GPU_TEST_UTILS)
GrGLFunction<GrGLGetErrorFn> make_get_error_with_random_oom(GrGLFunction<GrGLGetErrorFn> original) {
    struct GetErrorContext {
        SkRandom fRandom;
        GrGLFunction<GrGLGetErrorFn> fGetError;
    };
    auto* ctx = new GetErrorContext;
#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
    __lsan_ignore_object(ctx);
#endif
    ctx->fGetError = original;
    return GrGLFunction<GrGLGetErrorFn>([ctx]() {
        GrGLenum error = ctx->fGetError();
        return error == GR_GL_NO_ERROR
                       ? skia_rs_ganesh_gl_gpu_random_oom_filter_error(error, ctx->fRandom.nextU())
                       : error;
    });
}
#endif

sk_sp<GrDirectContext> MakeGL(sk_sp<const GrGLInterface> glInterface,
                              const GrContextOptions& options) {
#if defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
    SkASSERT(glInterface);
#endif
    auto direct = GrDirectContextPriv::Make(
            GrBackendApi::kOpenGL, options,
            GrContextThreadSafeProxyPriv::Make(GrBackendApi::kOpenGL, options));
#if defined(GPU_TEST_UTILS)
    if (options.fRandomGLOOM) {
        auto copy = sk_make_sp<GrGLInterface>(*glInterface);
        copy->fFunctions.fGetError =
                make_get_error_with_random_oom(glInterface->fFunctions.fGetError);
#if GR_GL_CHECK_ERROR
        copy->suppressErrorLogging();
#endif
        glInterface = std::move(copy);
    }
#endif
    GrDirectContextPriv::SetGpu(direct,
                                GrGLGpu::Make(std::move(glInterface), options, direct.get()));
    return GrDirectContextPriv::Init(direct) ? direct : nullptr;
}

}  // namespace GrDirectContexts

namespace SkContexts {
std::unique_ptr<SkContext> MakeGanesh(sk_sp<const GrGLInterface> glInterface,
                                      const SkContextOptions& contextOptions,
                                      const GrContextOptions& grOptions) {
    auto direct = GrDirectContexts::MakeGL(std::move(glInterface), grOptions);
    if (!direct) {
        return nullptr;
    }
    return SkContextCtorAccessor::MakeContext(
            contextOptions, std::make_unique<SkGaneshGPUContextAdapter>(std::move(direct)));
}
}  // namespace SkContexts

// ============================================================================
// 2. GrGLOpsRenderPass
// ============================================================================

void GrGLOpsRenderPass::set(GrRenderTarget* rt, bool useMSAASurface, const SkIRect& contentBounds,
                            GrSurfaceOrigin origin, const LoadAndStoreInfo& colorInfo,
                            const StencilLoadAndStoreInfo& stencilInfo) {
    SkASSERT(fGpu && !fRenderTarget && fGpu == rt->getContext()->priv().getGpu());
    this->INHERITED::set(rt, origin);
    fUseMultisampleFBO = useMSAASurface;
    fContentBounds = contentBounds;
    fColorLoadAndStoreInfo = colorInfo;
    fStencilLoadAndStoreInfo = stencilInfo;
}

GrNativeRect GrGLOpsRenderPass::dmsaaLoadStoreBounds() const {
    return from_rs_native_rect(skia_rs_ganesh_gl_gpu_dmsaa_load_store_bounds(
            static_cast<int32_t>(fOrigin), fRenderTarget->width(), fRenderTarget->height(),
            to_rs_irect(fContentBounds), fGpu->glCaps().framebufferResolvesMustBeFullSize()));
}

void GrGLOpsRenderPass::onBegin() {
    auto* glRT = static_cast<GrGLRenderTarget*>(fRenderTarget);
    uint32_t action = skia_rs_ganesh_gl_gpu_plan_begin_dmsaa_load(
            fUseMultisampleFBO, static_cast<uint32_t>(fColorLoadAndStoreInfo.fLoadOp),
            glRT->hasDynamicMSAAAttachment(), fGpu->glCaps().canResolveSingleToMSAA());
    if (action == 1) {
        fGpu->resolveRenderFBOs(glRT, this->dmsaaLoadStoreBounds().asSkIRect(),
                                GrGLGpu::ResolveDirection::kSingleToMSAA);
    } else if (action == 2) {
        fGpu->drawSingleIntoMSAAFBO(glRT, this->dmsaaLoadStoreBounds().asSkIRect());
    }
    fGpu->beginCommandBuffer(glRT, fUseMultisampleFBO, fContentBounds, fOrigin,
                             fColorLoadAndStoreInfo, fStencilLoadAndStoreInfo);
}

void GrGLOpsRenderPass::onEnd() {
    auto* glRT = static_cast<GrGLRenderTarget*>(fRenderTarget);
    fGpu->endCommandBuffer(glRT, fUseMultisampleFBO, fColorLoadAndStoreInfo,
                           fStencilLoadAndStoreInfo);
    if (skia_rs_ganesh_gl_gpu_should_end_dmsaa_resolve(
                fUseMultisampleFBO, static_cast<uint32_t>(fColorLoadAndStoreInfo.fStoreOp),
                glRT->hasDynamicMSAAAttachment())) {
        fGpu->resolveRenderFBOs(glRT, this->dmsaaLoadStoreBounds().asSkIRect(),
                                GrGLGpu::ResolveDirection::kMSAAToSingle, true);
    }
}

bool GrGLOpsRenderPass::onBindPipeline(const GrProgramInfo& programInfo, const SkRect&) {
    fPrimitiveType = programInfo.primitiveType();
    if (!fGpu->flushGLState(fRenderTarget, fUseMultisampleFBO, programInfo)) {
        return false;
    }
    const GrPipeline& pipeline = programInfo.pipeline();
    SkiaRsGlIRect dstRead =
            pipeline.hasDstReadBounds() ? to_rs_irect(pipeline.dstReadBounds()) : SkiaRsGlIRect{0, 0, 0, 0};
    fCurrentPipelineBounds = from_rs_irect(skia_rs_gl_bind_pipeline_bounds_and_scissor(
            fGpu->rustGl(), fRenderTarget->width(), fRenderTarget->height(),
            static_cast<int32_t>(fOrigin), pipeline.hasDstReadBounds(), dstRead,
            !pipeline.isScissorTestEnabled()));
    return true;
}

void GrGLOpsRenderPass::onSetScissorRect(const SkIRect& scissor) {
    GrScissorState scissorState(fRenderTarget->dimensions());
    if (scissorState.set(fCurrentPipelineBounds)) {
        (void)scissorState.intersect(scissor);
    }
    fGpu->flushScissor(scissorState, fRenderTarget->height(), fOrigin);
}

bool GrGLOpsRenderPass::onBindTextures(const GrGeometryProcessor& geomProc,
                                       const GrSurfaceProxy* const geomProcTextures[],
                                       const GrPipeline& pipeline) {
    GrGLProgram* program = fGpu->currentProgram();
    SkASSERT(program);
    program->bindTextures(geomProc, geomProcTextures, pipeline);
    return true;
}

void GrGLOpsRenderPass::onBindBuffers(sk_sp<const GrBuffer> indexBuffer,
                                      sk_sp<const GrBuffer> instanceBuffer,
                                      sk_sp<const GrBuffer> vertexBuffer,
                                      GrPrimitiveRestart primitiveRestart) {
    SkASSERT((primitiveRestart == GrPrimitiveRestart::kNo) || indexBuffer);
    GrGLProgram* program = fGpu->currentProgram();
    SkASSERT(program);
    SkDEBUGCODE(fDidBindInstanceBuffer = false; fDidBindVertexBuffer = false;)
    int numAttribs = program->numVertexAttributes() + program->numInstanceAttributes();
    fAttribArrayState = fGpu->bindInternalVertexArray(indexBuffer.get(), numAttribs, primitiveRestart);

    auto plan = skia_rs_ganesh_gl_gpu_plan_bind_buffers(
            fGpu->glCaps().baseVertexBaseInstanceSupport(),
            fGpu->glCaps().drawArraysBaseVertexIsBroken(),
            indexBuffer != nullptr, instanceBuffer != nullptr,
            instanceBuffer ? instanceBuffer->isCpuBuffer() : false,
            vertexBuffer != nullptr, vertexBuffer ? vertexBuffer->isCpuBuffer() : false);
    if (plan.bind_instance_now) {
        this->bindInstanceBuffer(instanceBuffer.get(), 0);
        SkDEBUGCODE(fDidBindInstanceBuffer = true;)
    }
    fActiveInstanceBuffer = std::move(instanceBuffer);
    if (plan.bind_vertex_now) {
        this->bindVertexBuffer(vertexBuffer.get(), 0);
        SkDEBUGCODE(fDidBindVertexBuffer = true;)
    }
    fActiveVertexBuffer = std::move(vertexBuffer);
    fActiveIndexBuffer = std::move(indexBuffer);
}

const void* GrGLOpsRenderPass::offsetForBaseIndex(int baseIndex) const {
    const size_t byteOffset = static_cast<size_t>(static_cast<ptrdiff_t>(baseIndex) * 2);
    if (fActiveIndexBuffer && fActiveIndexBuffer->isCpuBuffer()) {
        return static_cast<const GrCpuBuffer*>(fActiveIndexBuffer.get())->data() + byteOffset;
    }
    return reinterpret_cast<const void*>(byteOffset);
}

void GrGLOpsRenderPass::bindInstanceBuffer(const GrBuffer* instanceBuffer, int baseInstance) {
    GrGLProgram* program = fGpu->currentProgram();
    SkASSERT(program);
    if (int stride = program->instanceStride()) {
        SkASSERT(instanceBuffer);
        size_t off = baseInstance * static_cast<size_t>(stride);
        for (int i = 0; i < program->numInstanceAttributes(); ++i) {
            const auto& a = program->instanceAttribute(i);
            fAttribArrayState->set(fGpu, a.fLocation, instanceBuffer, a.fCPUType, a.fGPUType,
                                   stride, off + a.fOffset, 1);
        }
    }
}

void GrGLOpsRenderPass::bindVertexBuffer(const GrBuffer* vertexBuffer, int baseVertex) {
    GrGLProgram* program = fGpu->currentProgram();
    SkASSERT(program);
    if (int stride = program->vertexStride()) {
        SkASSERT(vertexBuffer);
        size_t off = baseVertex * static_cast<size_t>(stride);
        for (int i = 0; i < program->numVertexAttributes(); ++i) {
            const auto& a = program->vertexAttribute(i);
            fAttribArrayState->set(fGpu, a.fLocation, vertexBuffer, a.fCPUType, a.fGPUType,
                                   stride, off + a.fOffset, 0);
        }
    }
}

int GrGLOpsRenderPass::rebaseVertexBufferForDrawArrays(int baseVertex) {
    auto plan = skia_rs_ganesh_gl_gpu_plan_rebase_vertex_for_draw_arrays(
            fActiveVertexBuffer != nullptr,
            fActiveVertexBuffer ? fActiveVertexBuffer->isCpuBuffer() : false,
            fGpu->glCaps().drawArraysBaseVertexIsBroken(), baseVertex);
    SkASSERT(fDidBindVertexBuffer != plan.need_rebind);
    if (plan.need_rebind) {
        this->bindVertexBuffer(fActiveVertexBuffer.get(), baseVertex);
    }
    return plan.effective_base_vertex;
}

void GrGLOpsRenderPass::onDraw(int vertexCount, int baseVertex) {
    baseVertex = this->rebaseVertexBufferForDrawArrays(baseVertex);
    fGpu->stats()->incNumDraws();
    skia_rs_gl_draw_arrays(fGpu->rustGl(), static_cast<uint8_t>(fPrimitiveType),
                           baseVertex, vertexCount);
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onDrawIndexed(int indexCount, int baseIndex, uint16_t minIndexValue,
                                      uint16_t maxIndexValue, int baseVertex) {
    auto plan = skia_rs_ganesh_gl_gpu_plan_draw_indexed(
            fGpu->glCaps().baseVertexBaseInstanceSupport(),
            fActiveVertexBuffer != nullptr,
            fActiveVertexBuffer ? fActiveVertexBuffer->isCpuBuffer() : false,
            baseVertex, fGpu->glCaps().drawRangeElementsSupport());
    if (plan.rebind_vertex_buffer) {
        SkASSERT(!fDidBindVertexBuffer);
        this->bindVertexBuffer(fActiveVertexBuffer.get(), baseVertex);
    } else {
        SkASSERT(fGpu->glCaps().drawInstancedSupport() && fDidBindVertexBuffer);
    }
    fGpu->stats()->incNumDraws();
    skia_rs_gl_draw_indexed(
            fGpu->rustGl(), static_cast<uint8_t>(fPrimitiveType), plan.method, indexCount,
            minIndexValue, maxIndexValue, baseVertex,
            reinterpret_cast<size_t>(this->offsetForBaseIndex(baseIndex)));
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onDrawInstanced(int instanceCount, int baseInstance,
                                        int vertexCount, int baseVertex) {
    baseVertex = this->rebaseVertexBufferForDrawArrays(baseVertex);
    auto flags = skia_rs_ganesh_gl_gpu_plan_draw_instanced_flags(
            fGpu->glCaps().baseVertexBaseInstanceSupport(),
            fActiveVertexBuffer != nullptr,
            fActiveVertexBuffer ? fActiveVertexBuffer->isCpuBuffer() : false,
            fActiveInstanceBuffer != nullptr,
            fActiveInstanceBuffer ? fActiveInstanceBuffer->isCpuBuffer() : false, baseVertex);
    int maxInst = fGpu->glCaps().maxInstancesPerDrawWithoutCrashing(instanceCount);
    for (int i = 0; i < instanceCount; i += maxInst) {
        int cnt = std::min(instanceCount - i, maxInst);
        int base = baseInstance + i;
        if (!flags.can_use_base_instance) {
            SkASSERT(!fDidBindInstanceBuffer);
            this->bindInstanceBuffer(fActiveInstanceBuffer.get(), base);
        }
        fGpu->stats()->incNumDraws();
        skia_rs_gl_draw_arrays_instanced(
                fGpu->rustGl(), static_cast<uint8_t>(fPrimitiveType), baseVertex, vertexCount,
                cnt, static_cast<uint32_t>(base), flags.can_use_base_instance);
    }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onDrawIndexedInstanced(int indexCount, int baseIndex, int instanceCount,
                                               int baseInstance, int baseVertex) {
    auto flags = skia_rs_ganesh_gl_gpu_plan_draw_instanced_flags(
            fGpu->glCaps().baseVertexBaseInstanceSupport(),
            fActiveVertexBuffer != nullptr,
            fActiveVertexBuffer ? fActiveVertexBuffer->isCpuBuffer() : false,
            fActiveInstanceBuffer != nullptr,
            fActiveInstanceBuffer ? fActiveInstanceBuffer->isCpuBuffer() : false, baseVertex);
    if (!flags.can_use_base_vertex) {
        SkASSERT(!fDidBindVertexBuffer);
        this->bindVertexBuffer(fActiveVertexBuffer.get(), baseVertex);
        baseVertex = flags.effective_base_vertex;
    }
    size_t idxAddr = reinterpret_cast<size_t>(this->offsetForBaseIndex(baseIndex));
    int maxInst = fGpu->glCaps().maxInstancesPerDrawWithoutCrashing(instanceCount);
    for (int i = 0; i < instanceCount; i += maxInst) {
        int cnt = std::min(instanceCount - i, maxInst);
        int base = baseInstance + i;
        if (!flags.can_use_base_instance) {
            SkASSERT(!fDidBindInstanceBuffer);
            this->bindInstanceBuffer(fActiveInstanceBuffer.get(), base);
        }
        fGpu->stats()->incNumDraws();
        skia_rs_gl_draw_elements_instanced(
                fGpu->rustGl(), static_cast<uint8_t>(fPrimitiveType), indexCount, idxAddr, cnt,
                baseVertex, static_cast<uint32_t>(base), flags.can_use_base_instance);
    }
    fGpu->didDrawTo(fRenderTarget);
}

static int32_t exec_indirect_draw(GrGLGpu* gpu, GrPrimitiveType prim, bool indexed,
                                  const GrBuffer* buf, size_t offset, int drawCount,
                                  const GrBuffer* idxBuf) {
    bool isCpu = buf->isCpuBuffer();
    const char* cpuPtr = isCpu ? static_cast<const GrCpuBuffer*>(buf)->data() : nullptr;
    const auto* glBuf = isCpu ? nullptr : static_cast<const GrGLBuffer*>(buf);
    bool hasIdx = idxBuf != nullptr;
    bool idxCpu = hasIdx && idxBuf->isCpuBuffer();
    size_t idxAddr = idxCpu ? reinterpret_cast<uintptr_t>(
                                      static_cast<const GrCpuBuffer*>(idxBuf)->data())
                            : 0;
    const SkiaRsGlDrawIndirectCmd* cmdsA =
            (!indexed && isCpu) ? reinterpret_cast<const SkiaRsGlDrawIndirectCmd*>(cpuPtr + offset)
                                : nullptr;
    const SkiaRsGlDrawIndexedIndirectCmd* cmdsI =
            (indexed && isCpu)
                    ? reinterpret_cast<const SkiaRsGlDrawIndexedIndirectCmd*>(cpuPtr + offset)
                    : nullptr;
    return skia_rs_gl_draw_indirect(
            gpu->rustGl(), static_cast<uint8_t>(prim), indexed, isCpu,
            glBuf ? glBuf->bufferID() : 0, glBuf ? glBuf->uniqueID().asUInt() : 0,
            reinterpret_cast<size_t>(cpuPtr), offset, drawCount, cmdsA, cmdsI,
            hasIdx, idxCpu, idxAddr);
}

void GrGLOpsRenderPass::onDrawIndirect(const GrBuffer* drawIndirectBuffer, size_t offset,
                                       int drawCount) {
    SkASSERT(fGpu->caps()->nativeDrawIndirectSupport() &&
             fGpu->glCaps().baseVertexBaseInstanceSupport());
    if (fGpu->glCaps().drawArraysBaseVertexIsBroken()) {
        this->bindVertexBuffer(fActiveVertexBuffer.get(), 0);
    }
    int32_t n = exec_indirect_draw(fGpu, fPrimitiveType, false, drawIndirectBuffer, offset,
                                   drawCount, nullptr);
    if (n < 0) {
        fGpu->stats()->incNumDraws();
        return;
    }
    for (int32_t i = 0; i < n; ++i) { fGpu->stats()->incNumDraws(); }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onDrawIndexedIndirect(const GrBuffer* drawIndirectBuffer, size_t offset,
                                              int drawCount) {
    SkASSERT(fGpu->caps()->nativeDrawIndirectSupport() &&
             !fGpu->caps()->nativeDrawIndexedIndirectIsBroken() &&
             fGpu->glCaps().baseVertexBaseInstanceSupport() && fDidBindVertexBuffer);
    int32_t n = exec_indirect_draw(fGpu, fPrimitiveType, true, drawIndirectBuffer, offset,
                                   drawCount, fActiveIndexBuffer.get());
    if (n < 0) {
        fGpu->stats()->incNumDraws();
        return;
    }
    for (int32_t i = 0; i < n; ++i) { fGpu->stats()->incNumDraws(); }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::multiDrawArraysANGLEOrWebGL(const GrBuffer* buf, size_t off, int cnt) {
    this->onDrawIndirect(buf, off, cnt);
}
void GrGLOpsRenderPass::multiDrawElementsANGLEOrWebGL(const GrBuffer* buf, size_t off, int cnt) {
    this->onDrawIndexedIndirect(buf, off, cnt);
}

void GrGLOpsRenderPass::onClear(const GrScissorState& scissor, std::array<float, 4> color) {
    fGpu->clear(scissor, color, fRenderTarget, fUseMultisampleFBO, fOrigin);
}
void GrGLOpsRenderPass::onClearStencilClip(const GrScissorState& scissor, bool insideStencilMask) {
    fGpu->clearStencilClip(scissor, insideStencilMask, fRenderTarget, fUseMultisampleFBO, fOrigin);
}

// ============================================================================
// 3. GrGLGpu
// ============================================================================

std::unique_ptr<GrGpu> GrGLGpu::Make(sk_sp<const GrGLInterface> interface,
                                     const GrContextOptions& options,
                                     GrDirectContext* direct) {
#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
    if (!interface) {
        interface = GrGLMakeNativeInterface();
    }
#endif
    if (!interface) {
        return nullptr;
    }
    auto glContext = GrGLContext::Make(std::move(interface), options);
    return glContext ? std::unique_ptr<GrGpu>(new GrGLGpu(std::move(glContext), direct)) : nullptr;
}

GrGLGpu::GrGLGpu(std::unique_ptr<GrGLContext> ctx, GrDirectContext* dContext)
        : GrGpu(dContext)
        , fGLContext(std::move(ctx))
        , fProgramCache(new ProgramCache(dContext->priv().options().fRuntimeProgramCacheSize))
        , fFinishCallbacks(this) {
    SkASSERT(fGLContext);
    SkiaRsGlCapsConfig cfg = build_caps_config(*fGLContext);
    fRustGl = skia_rs_gl_executor_new(
            this->glInterface(), &kGlProcs, &cfg, this,
            +[](void* c) { static_cast<GrGLGpu*>(c)->setOOMed(); }, &check_iface_oom);
    this->clearErrorsAndCheckForOOM();
    this->checkAndResetOOMed();
    this->initCaps(sk_ref_sp(fGLContext->caps()));
}

GrGLGpu::~GrGLGpu() {
    fCopyProgramArrayBuffer.reset();
    fMipmapProgramArrayBuffer.reset();
    if (fProgramCache) {
        fProgramCache->reset();
    }
    fHWProgram.reset();
    for (auto& p : fCopyPrograms) { skia_rs_gl_program_delete(fRustGl, p.fProgram); }
    for (auto& p : fMipmapPrograms) { skia_rs_gl_program_delete(fRustGl, p.fProgram); }
    skia_rs_gl_cleanup_or_abandon(fRustGl, /*cleanup=*/true);
    fFinishCallbacks.callAll(true);
    skia_rs_gl_executor_destroy(fRustGl);
    fRustGl = nullptr;
}

void GrGLGpu::disconnect(DisconnectType type) {
    INHERITED::disconnect(type);
    bool cleanup = (DisconnectType::kCleanup == type);
    if (cleanup) {
        for (auto& p : fCopyPrograms) { skia_rs_gl_program_delete(fRustGl, p.fProgram); }
        for (auto& p : fMipmapPrograms) { skia_rs_gl_program_delete(fRustGl, p.fProgram); }
    } else if (fProgramCache) {
        fProgramCache->abandon();
    }
    skia_rs_gl_cleanup_or_abandon(fRustGl, cleanup);
    fHWProgram.reset();
    fProgramCache->reset();
    fProgramCache.reset();
    fCopyProgramArrayBuffer.reset();
    for (auto& p : fCopyPrograms) { p.fProgram = 0; }
    fMipmapProgramArrayBuffer.reset();
    for (auto& p : fMipmapPrograms) { p.fProgram = 0; }
    fFinishCallbacks.callAll(cleanup);
}

GrThreadSafePipelineBuilder* GrGLGpu::pipelineBuilder() { return fProgramCache.get(); }
sk_sp<GrThreadSafePipelineBuilder> GrGLGpu::refPipelineBuilder() { return fProgramCache; }

void GrGLGpu::onResetContext(uint32_t resetBits) {
    skia_rs_gl_reset_context(fRustGl, resetBits);
    if (resetBits & kVertex_GrGLBackendState) {
        fHWVertexArrayState.invalidate();
    }
    if (resetBits & kProgram_GrGLBackendState) {
        fHWProgram.reset();
    }
}

static bool check_backend_texture_common(const GrBackendTexture& backendTex, const GrGLCaps& caps,
                                         GrGLTexture::Desc* desc, bool compressedOnly) {
    GrGLTextureInfo info;
    bool hasInfo = GrBackendTextures::GetGLTextureInfo(backendTex, &info);
    GrGLFormat glFmt = hasInfo ? GrGLFormatFromGLEnum(info.fFormat) : GrGLFormat::kUnknown;
    if (!skia_rs_ganesh_gl_gpu_validate_backend_texture(
                hasInfo, hasInfo ? info.fID : 0, hasInfo ? info.fFormat : 0,
                static_cast<uint32_t>(glFmt), hasInfo ? info.fTarget : 0,
                hasInfo && info.fProtected == skgpu::Protected::kYes,
                caps.supportsProtectedContent(), caps.shaderCaps()->fExternalTextureSupport,
                caps.rectangleTextureSupport(), false, compressedOnly)) {
        return false;
    }
    desc->fSize = {backendTex.width(), backendTex.height()};
    desc->fTarget = info.fTarget;
    desc->fID = info.fID;
    desc->fFormat = glFmt;
    desc->fIsProtected = skgpu::Protected(info.fProtected == skgpu::Protected::kYes ||
                                          caps.strictProtectedness());
    return true;
}

static sk_sp<GrGLTextureParameters> get_gl_texture_params(const GrBackendTexture& backendTex) {
    auto* data = static_cast<const GrGLBackendTextureData*>(
            GrBackendSurfacePriv::GetBackendData(backendTex));
    SkASSERT(data);
    return data->info().refParameters();
}

sk_sp<GrTexture> GrGLGpu::onWrapBackendTexture(const GrBackendTexture& backendTex,
                                               GrWrapOwnership ownership,
                                               GrWrapCacheable cacheable, GrIOType ioType) {
    GrGLTexture::Desc desc;
    if (!check_backend_texture_common(backendTex, this->glCaps(), &desc, false)) {
        return nullptr;
    }
    desc.fOwnership = (kBorrow_GrWrapOwnership == ownership) ? GrBackendObjectOwnership::kBorrowed
                                                             : GrBackendObjectOwnership::kOwned;
    auto mip = backendTex.hasMipmaps() ? GrMipmapStatus::kValid : GrMipmapStatus::kNotAllocated;
    auto tex = GrGLTexture::MakeWrapped(this, mip, desc, get_gl_texture_params(backendTex),
                                        cacheable, ioType, backendTex.getLabel());
    if (this->glCaps().isFormatRenderable(backendTex.getBackendFormat(), 1)) {
        tex->baseLevelWasBoundToFBO();
    }
    return tex;
}

sk_sp<GrTexture> GrGLGpu::onWrapCompressedBackendTexture(const GrBackendTexture& backendTex,
                                                         GrWrapOwnership ownership,
                                                         GrWrapCacheable cacheable) {
    GrGLTexture::Desc desc;
    if (!check_backend_texture_common(backendTex, this->glCaps(), &desc, true)) {
        return nullptr;
    }
    desc.fOwnership = (kBorrow_GrWrapOwnership == ownership) ? GrBackendObjectOwnership::kBorrowed
                                                             : GrBackendObjectOwnership::kOwned;
    auto mip = backendTex.hasMipmaps() ? GrMipmapStatus::kValid : GrMipmapStatus::kNotAllocated;
    return GrGLTexture::MakeWrapped(this, mip, desc, get_gl_texture_params(backendTex),
                                    cacheable, kRead_GrIOType, backendTex.getLabel());
}

sk_sp<GrTexture> GrGLGpu::onWrapRenderableBackendTexture(const GrBackendTexture& backendTex,
                                                         int sampleCnt, GrWrapOwnership ownership,
                                                         GrWrapCacheable cacheable) {
    const GrGLCaps& caps = this->glCaps();
    GrGLTexture::Desc desc;
    if (!check_backend_texture_common(backendTex, caps, &desc, false) ||
        GR_GL_TEXTURE_EXTERNAL == desc.fTarget) {
        return nullptr;
    }
    desc.fOwnership = (kBorrow_GrWrapOwnership == ownership) ? GrBackendObjectOwnership::kBorrowed
                                                             : GrBackendObjectOwnership::kOwned;
    sampleCnt = caps.getRenderTargetSampleCount(sampleCnt, desc.fFormat);
    GrGLRenderTarget::IDs rtIDs;
    if (!this->createRenderTargetObjects(desc, sampleCnt, &rtIDs)) {
        return nullptr;
    }
    auto mip = backendTex.hasMipmaps() ? GrMipmapStatus::kDirty : GrMipmapStatus::kNotAllocated;
    auto texRT = GrGLTextureRenderTarget::MakeWrapped(
            this, sampleCnt, desc, get_gl_texture_params(backendTex), rtIDs, cacheable, mip,
            backendTex.getLabel());
    texRT->baseLevelWasBoundToFBO();
    return texRT;
}

sk_sp<GrRenderTarget> GrGLGpu::onWrapBackendRenderTarget(const GrBackendRenderTarget& backendRT) {
    GrGLFramebufferInfo info;
    if (!GrBackendRenderTargets::GetGLFramebufferInfo(backendRT, &info) ||
        (backendRT.isProtected() && !this->glCaps().supportsProtectedContent())) {
        return nullptr;
    }
    const auto format = GrBackendFormats::AsGLFormat(backendRT.getBackendFormat());
    if (!this->glCaps().isFormatRenderable(format, backendRT.sampleCnt())) {
        return nullptr;
    }
    int sampleCount = this->glCaps().getRenderTargetSampleCount(backendRT.sampleCnt(), format);
    GrGLRenderTarget::IDs rtIDs;
    rtIDs.fSingleSampleFBOID = (sampleCount <= 1) ? info.fFBOID : GrGLRenderTarget::kUnresolvableFBOID;
    rtIDs.fMultisampleFBOID = (sampleCount > 1) ? info.fFBOID : GrGLRenderTarget::kUnresolvableFBOID;
    rtIDs.fMSColorRenderbufferID = 0;
    rtIDs.fRTFBOOwnership = GrBackendObjectOwnership::kBorrowed;
    rtIDs.fTotalMemorySamplesPerPixel = sampleCount;
    return GrGLRenderTarget::MakeWrapped(this, backendRT.dimensions(), format, sampleCount, rtIDs,
                                         backendRT.stencilBits(),
                                         skgpu::Protected(backendRT.isProtected()),
                                         "GLGpu_WrapBackendRenderTarget");
}

static bool check_write_and_transfer_input(GrGLTexture* glTex) {
    return glTex != nullptr && GR_GL_TEXTURE_EXTERNAL != glTex->target();
}

bool GrGLGpu::onWritePixels(GrSurface* surface, SkIRect rect, GrColorType surfaceColorType,
                            GrColorType srcColorType, const GrMipLevel texels[],
                            int mipLevelCount, bool) {
    auto* glTex = static_cast<GrGLTexture*>(surface->asTexture());
    if (!check_write_and_transfer_input(glTex)) {
        return false;
    }
    skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, glTex->target(), glTex->textureID());
    if (mipLevelCount && this->glCaps().mipmapLevelControlSupport()) {
        reset_mipmap_levels_if_needed(this, glTex->parameters(), glTex->target(),
                                      glTex->maxMipmapLevel());
    }
    if (this->glCaps().flushBeforeWritePixels()) {
        skia_rs_gl_flush(fRustGl, true);
    }
    return this->uploadColorTypeTexData(glTex->format(), surfaceColorType, glTex->dimensions(),
                                        glTex->target(), rect, srcColorType, texels, mipLevelCount);
}

bool GrGLGpu::onTransferFromBufferToBuffer(sk_sp<GrGpuBuffer> src, size_t srcOffset,
                                           sk_sp<GrGpuBuffer> dst, size_t dstOffset, size_t size) {
    SkASSERT(!src->isMapped() && !dst->isMapped());
    auto* glSrc = static_cast<const GrGLBuffer*>(src.get());
    auto* glDst = static_cast<const GrGLBuffer*>(dst.get());
    skia_rs_gl_copy_buffer_sub_data(fRustGl, glSrc->bufferID(), glSrc->uniqueID().asUInt(),
                                    srcOffset, glDst->bufferID(), glDst->uniqueID().asUInt(),
                                    dstOffset, size);
    return true;
}

bool GrGLGpu::onTransferPixelsTo(GrTexture* texture, SkIRect rect, GrColorType textureColorType,
                                 GrColorType bufferColorType, sk_sp<GrGpuBuffer> transferBuffer,
                                 size_t offset, size_t rowBytes) {
    auto* glTex = static_cast<GrGLTexture*>(texture);
    if (!check_write_and_transfer_input(glTex)) {
        return false;
    }
    GrGLenum extFmt = 0, extTy = 0;
    this->glCaps().getTexSubImageExternalFormatAndType(
            glTex->format(), textureColorType, bufferColorType, &extFmt, &extTy);
    if (!extFmt || !extTy) {
        return false;
    }
    const auto* glBuf = static_cast<const GrGLBuffer*>(transferBuffer.get());
    skia_rs_gl_transfer_pixels_to(fRustGl, glTex->target(), glTex->textureID(), glBuf->bufferID(),
                                  glBuf->uniqueID().asUInt(), to_rs_irect(rect), offset, rowBytes,
                                  GrColorTypeBytesPerPixel(bufferColorType), extFmt, extTy);
    return true;
}

bool GrGLGpu::onTransferPixelsFrom(GrSurface* surface, SkIRect rect, GrColorType surfaceColorType,
                                   GrColorType dstColorType, sk_sp<GrGpuBuffer> transferBuffer,
                                   size_t offset) {
    this->bindBuffer(GrGpuBufferType::kXferGpuToCpu, transferBuffer.get());
    return this->readOrTransferPixelsFrom(surface, rect, surfaceColorType, dstColorType,
                                          reinterpret_cast<void*>(offset), rect.width());
}

bool GrGLGpu::uploadColorTypeTexData(GrGLFormat textureFormat, GrColorType textureColorType,
                                     SkISize texDims, GrGLenum target, SkIRect dstRect,
                                     GrColorType srcColorType, const GrMipLevel texels[],
                                     int mipLevelCount) {
    GrGLenum extFmt = 0, extTy = 0;
    this->glCaps().getTexSubImageExternalFormatAndType(
            textureFormat, textureColorType, srcColorType, &extFmt, &extTy);
    if (!extFmt || !extTy) {
        return false;
    }
    this->uploadTexData(texDims, target, dstRect, extFmt, extTy,
                        GrColorTypeBytesPerPixel(srcColorType), texels, mipLevelCount);
    return true;
}

bool GrGLGpu::uploadColorToTex(GrGLFormat textureFormat, SkISize texDims, GrGLenum target,
                               std::array<float, 4> color, uint32_t levelMask) {
    GrColorType colorType;
    GrGLenum extFmt = 0, extTy = 0;
    this->glCaps().getTexSubImageDefaultFormatTypeAndColorType(
            textureFormat, &extFmt, &extTy, &colorType);
    if (colorType == GrColorType::kUnknown) {
        return false;
    }
    std::unique_ptr<char[]> storage;
    size_t bpp = 0;
    int numLevels = SkMipmap::ComputeLevelCount(texDims) + 1;
    STArray<16, GrMipLevel> levels;
    levels.resize(numLevels);
    SkISize d = texDims;
    for (int i = 0; i < numLevels; ++i, d = {std::max(d.width() >> 1, 1), std::max(d.height() >> 1, 1)}) {
        if (levelMask & (1u << i)) {
            if (!storage) {
                GrImageInfo ii(colorType, kUnpremul_SkAlphaType, nullptr, d);
                storage.reset(new char[ii.minRowBytes() * d.height()]);
                if (!GrClearImage(ii, storage.get(), ii.minRowBytes(), color)) {
                    return false;
                }
                bpp = ii.bpp();
            }
            levels[i] = {storage.get(), d.width() * bpp, nullptr};
        }
    }
    this->uploadTexData(texDims, target, SkIRect::MakeSize(texDims), extFmt, extTy, bpp,
                        levels.begin(), levels.size());
    return true;
}

void GrGLGpu::uploadTexData(SkISize texDims, GrGLenum target, SkIRect dstRect,
                            GrGLenum externalFormat, GrGLenum externalType, size_t bpp,
                            const GrMipLevel texels[], int mipLevelCount) {
    SkASSERT(!texDims.isEmpty() && !dstRect.isEmpty() && mipLevelCount > 0);
    STArray<16, size_t> addrs, rowBytes;
    addrs.reserve_exact(mipLevelCount);
    rowBytes.reserve_exact(mipLevelCount);
    for (int i = 0; i < mipLevelCount; ++i) {
        addrs.push_back(reinterpret_cast<size_t>(texels[i].fPixels));
        rowBytes.push_back(texels[i].fRowBytes);
    }
    skia_rs_gl_upload_tex_data(fRustGl, target, to_rs_irect(dstRect), externalFormat, externalType,
                               bpp, addrs.data(), rowBytes.data(),
                               static_cast<size_t>(mipLevelCount));
}

bool GrGLGpu::uploadCompressedTexData(SkTextureCompressionType compressionType, GrGLFormat format,
                                      SkISize dimensions, skgpu::Mipmapped mipmapped,
                                      GrGLenum target, const void* data, size_t) {
    GrGLenum internalFmt = this->glCaps().getTexImageOrStorageInternalFormat(format);
    if (!internalFmt) {
        return false;
    }
    int numLevels = (mipmapped == skgpu::Mipmapped::kYes)
                            ? SkMipmap::ComputeLevelCount(dimensions) + 1
                            : 1;
    STArray<16, size_t> levelSizes;
    levelSizes.reserve_exact(numLevels);
    SkISize d = dimensions;
    for (int i = 0; i < numLevels; ++i) {
        levelSizes.push_back(SkCompressedDataSize(compressionType, d, nullptr, false));
        d = {std::max(1, d.width() / 2), std::max(1, d.height() / 2)};
    }
    return skia_rs_gl_upload_compressed_tex_data(
            fRustGl, target, internalFmt, this->glCaps().formatSupportsTexStorage(format),
            dimensions.width(), dimensions.height(), data, levelSizes.data(),
            static_cast<size_t>(numLevels));
}

bool GrGLGpu::createRenderTargetObjects(const GrGLTexture::Desc& desc, int sampleCount,
                                        GrGLRenderTarget::IDs* rtIDs) {
    rtIDs->fRTFBOOwnership = GrBackendObjectOwnership::kOwned;
    return skia_rs_gl_create_rt_objects(
            fRustGl, static_cast<uint32_t>(desc.fFormat), desc.fTarget, desc.fID,
            desc.fSize.width(), desc.fSize.height(), sampleCount,
            this->glCaps().getRenderbufferInternalFormat(desc.fFormat),
            &rtIDs->fSingleSampleFBOID, &rtIDs->fMultisampleFBOID,
            &rtIDs->fMSColorRenderbufferID, &rtIDs->fTotalMemorySamplesPerPixel);
}

sk_sp<GrTexture> GrGLGpu::onCreateTexture(SkISize dimensions, const GrBackendFormat& format,
                                          GrRenderable renderable, int renderTargetSampleCnt,
                                          skgpu::Budgeted budgeted, GrProtected isProtected,
                                          int mipLevelCount, uint32_t levelClearMask,
                                          std::string_view label) {
    if (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent()) {
        return nullptr;
    }
    GrMipmapStatus mipStatus =
            mipLevelCount > 1 ? GrMipmapStatus::kDirty : GrMipmapStatus::kNotAllocated;
    GrGLTextureParameters::SamplerOverriddenState initialState;
    GrGLTexture::Desc texDesc;
    texDesc.fSize = dimensions;
    texDesc.fTarget = skia_rs_ganesh_gl_gpu_plan_create_texture_target(
            static_cast<uint32_t>(format.textureType()), mipLevelCount,
            this->glCaps().rectangleTextureSupport());
    if (texDesc.fTarget == 0) {
        return nullptr;
    }
    texDesc.fFormat = GrBackendFormats::AsGLFormat(format);
    texDesc.fOwnership = GrBackendObjectOwnership::kOwned;
    texDesc.fIsProtected = skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                            this->glCaps().strictProtectedness());
    texDesc.fID = this->createTexture(dimensions, texDesc.fFormat, texDesc.fTarget, renderable,
                                      &initialState, mipLevelCount, texDesc.fIsProtected, label);
    if (!texDesc.fID) {
        return nullptr;
    }
    sk_sp<GrGLTexture> tex;
    if (renderable == GrRenderable::kYes) {
        skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, texDesc.fTarget, 0);
        GrGLRenderTarget::IDs rtIDs;
        if (!this->createRenderTargetObjects(texDesc, renderTargetSampleCnt, &rtIDs)) {
            skia_rs_gl_delete_texture(fRustGl, texDesc.fID);
            return nullptr;
        }
        tex = sk_make_sp<GrGLTextureRenderTarget>(
                this, budgeted, renderTargetSampleCnt, texDesc, rtIDs, mipStatus, label);
        tex->baseLevelWasBoundToFBO();
    } else {
        tex = sk_make_sp<GrGLTexture>(this, budgeted, texDesc, mipStatus, label);
    }
    tex->parameters()->set(&initialState, GrGLTextureParameters::NonsamplerState(),
                           skia_rs_gl_reset_timestamp(fRustGl));

    uint32_t clearStrat = skia_rs_ganesh_gl_gpu_plan_create_texture_clear_strategy(
            levelClearMask, this->glCaps().clearTextureSupport(),
            this->glCaps().canFormatBeFBOColorAttachment(texDesc.fFormat),
            this->glCaps().performColorClearsAsDraws());
    if (clearStrat == 1) {
        GrGLenum extFmt, extTy;
        GrColorType ct;
        this->glCaps().getTexSubImageDefaultFormatTypeAndColorType(
                texDesc.fFormat, &extFmt, &extTy, &ct);
        skia_rs_gl_clear_tex_image_levels(fRustGl, tex->textureID(), mipLevelCount,
                                          levelClearMask, extFmt, extTy);
    } else if (clearStrat == 2) {
        static constexpr float kZero[4] = {0, 0, 0, 0};
        skia_rs_gl_flush_scissor_test(fRustGl, false);
        skia_rs_gl_disable_window_rectangles(fRustGl);
        skia_rs_gl_flush_color_write(fRustGl, true);
        skia_rs_gl_flush_clear_color(fRustGl, kZero);
        for (int i = 0; i < mipLevelCount; ++i) {
            if (levelClearMask & (1U << i)) {
                this->bindSurfaceFBOForPixelOps(tex.get(), i, GR_GL_FRAMEBUFFER, kDst_TempFBOTarget);
                skia_rs_gl_clear_color_only(fRustGl);
                this->unbindSurfaceFBOForPixelOps(tex.get(), i, GR_GL_FRAMEBUFFER);
            }
        }
        skia_rs_gl_invalidate_bound_rt(fRustGl);
    } else if (clearStrat == 3) {
        skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, texDesc.fTarget, tex->textureID());
        this->uploadColorToTex(texDesc.fFormat, texDesc.fSize, texDesc.fTarget, {}, levelClearMask);
    }
    return tex;
}

sk_sp<GrTexture> GrGLGpu::onCreateCompressedTexture(SkISize dimensions,
                                                    const GrBackendFormat& format,
                                                    skgpu::Budgeted budgeted,
                                                    skgpu::Mipmapped mipmapped,
                                                    GrProtected isProtected,
                                                    const void* data, size_t dataSize) {
    if (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent()) {
        return nullptr;
    }
    auto compression = GrBackendFormatToCompressionType(format);
    GrGLTextureParameters::SamplerOverriddenState initialState;
    GrGLTexture::Desc desc;
    desc.fSize = dimensions;
    desc.fTarget = GR_GL_TEXTURE_2D;
    desc.fOwnership = GrBackendObjectOwnership::kOwned;
    desc.fFormat = GrBackendFormats::AsGLFormat(format);
    desc.fIsProtected = skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                         this->glCaps().strictProtectedness());
    desc.fID = this->createCompressedTexture2D(
            desc.fSize, compression, desc.fFormat, mipmapped, desc.fIsProtected, &initialState);
    if (!desc.fID) {
        return nullptr;
    }
    if (data && !this->uploadCompressedTexData(compression, desc.fFormat, dimensions, mipmapped,
                                               GR_GL_TEXTURE_2D, data, dataSize)) {
        skia_rs_gl_delete_texture(fRustGl, desc.fID);
        return nullptr;
    }
    skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, GR_GL_TEXTURE_2D, 0);
    auto mipStatus =
            mipmapped == skgpu::Mipmapped::kYes ? GrMipmapStatus::kValid : GrMipmapStatus::kNotAllocated;
    auto tex = sk_make_sp<GrGLTexture>(this, budgeted, desc, mipStatus,
                                       "GLGpuCreateCompressedTexture");
    tex->parameters()->set(&initialState, GrGLTextureParameters::NonsamplerState(),
                           skia_rs_gl_reset_timestamp(fRustGl));
    return tex;
}

GrBackendTexture GrGLGpu::onCreateCompressedBackendTexture(SkISize dimensions,
                                                           const GrBackendFormat& format,
                                                           skgpu::Mipmapped mipmapped,
                                                           GrProtected isProtected) {
    if (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent()) {
        return {};
    }
    this->handleDirtyContext();
    GrGLFormat glFormat = GrBackendFormats::AsGLFormat(format);
    if (glFormat == GrGLFormat::kUnknown) {
        return {};
    }
    GrGLTextureInfo info{GR_GL_TEXTURE_2D, 0, GrGLFormatToEnum(glFormat),
                         skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                          this->glCaps().strictProtectedness())};
    GrGLTextureParameters::SamplerOverriddenState initialState;
    info.fID = this->createCompressedTexture2D(
            dimensions, GrBackendFormatToCompressionType(format), glFormat, mipmapped,
            info.fProtected, &initialState);
    if (!info.fID) {
        return {};
    }
    skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, GR_GL_TEXTURE_2D, 0);
    auto params = sk_make_sp<GrGLTextureParameters>();
    params->set(&initialState, GrGLTextureParameters::NonsamplerState(),
                skia_rs_gl_reset_timestamp(fRustGl));
    return GrBackendTextures::MakeGL(dimensions.width(), dimensions.height(), mipmapped, info,
                                     std::move(params));
}

bool GrGLGpu::onUpdateCompressedBackendTexture(const GrBackendTexture& backendTexture,
                                               sk_sp<skgpu::RefCntedCallback>,
                                               const void* data, size_t length) {
    GrGLTextureInfo info;
    SkAssertResult(GrBackendTextures::GetGLTextureInfo(backendTexture, &info));
    GrBackendFormat format = backendTexture.getBackendFormat();
    GrGLFormat glFormat = GrBackendFormats::AsGLFormat(format);
    if (glFormat == GrGLFormat::kUnknown) {
        return false;
    }
    skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, info.fTarget, info.fID);
    if (backendTexture.hasMipmaps() && this->glCaps().mipmapLevelControlSupport()) {
        int maxLvl = SkMipmap::ComputeLevelCount(backendTexture.width(), backendTexture.height());
        reset_mipmap_levels_if_needed(this, get_gl_texture_params(backendTexture).get(),
                                      info.fTarget, maxLvl);
    }
    bool ok = this->uploadCompressedTexData(
            GrBackendFormatToCompressionType(format), glFormat, backendTexture.dimensions(),
            backendTexture.hasMipmaps() ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo,
            GR_GL_TEXTURE_2D, data, length);
    skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, info.fTarget, 0);
    return ok;
}

int GrGLGpu::getCompatibleStencilIndex(GrGLFormat format) {
    if (this->glCaps().avoidStencilBuffers()) {
        return -1;
    }
    if (!this->glCaps().hasStencilFormatBeenDeterminedForFormat(format)) {
        GrGLuint colorID = this->createTexture({16, 16}, format, GR_GL_TEXTURE_2D,
                                               GrRenderable::kYes, nullptr, 1,
                                               skgpu::Protected::kNo, "Skia");
        if (!colorID) {
            return -1;
        }
        const auto& fmts = this->glCaps().stencilFormats();
        STArray<16, uint32_t> enums;
        STArray<16, bool> packed;
        for (GrGLFormat sf : fmts) {
            enums.push_back(GrGLFormatToEnum(sf));
            packed.push_back(GrGLFormatIsPackedDepthStencil(sf));
        }
        int idx = skia_rs_gl_probe_compatible_stencil_index(
                fRustGl, colorID, enums.data(), packed.data(), static_cast<size_t>(fmts.size()));
        fGLContext->caps()->setStencilFormatIndexForFormat(format, idx);
    }
    return this->glCaps().getStencilFormatIndexForFormat(format);
}

GrGLuint GrGLGpu::createCompressedTexture2D(
        SkISize, SkTextureCompressionType, GrGLFormat format, skgpu::Mipmapped,
        GrProtected isProtected, GrGLTextureParameters::SamplerOverriddenState* initialState) {
    if (format == GrGLFormat::kUnknown) {
        return 0;
    }
    SkiaRsGlSamplerState out{};
    GrGLuint id = skia_rs_gl_create_compressed_texture_2d(
            fRustGl, isProtected == GrProtected::kYes, &out);
    if (id && initialState) {
        *initialState = from_rs_sampler_state(out);
    }
    return id;
}

GrGLuint GrGLGpu::createTexture(SkISize dimensions, GrGLFormat format, GrGLenum target,
                                GrRenderable renderable,
                                GrGLTextureParameters::SamplerOverriddenState* initialState,
                                int mipLevelCount, GrProtected isProtected,
                                std::string_view label) {
    GrGLenum internalFmt = this->glCaps().getTexImageOrStorageInternalFormat(format);
    bool useStorage = this->glCaps().formatSupportsTexStorage(format);
    GrGLenum extFmt = 0, extTy = 0;
    if (internalFmt && !useStorage) {
        this->glCaps().getTexImageExternalFormatAndType(format, &extFmt, &extTy);
    }
    SkiaRsGlSamplerState out{};
    GrGLuint id = skia_rs_gl_create_texture(
            fRustGl, dimensions.width(), dimensions.height(), target,
            renderable == GrRenderable::kYes, mipLevelCount, isProtected == GrProtected::kYes,
            internalFmt, useStorage, extFmt, extTy,
            reinterpret_cast<const uint8_t*>(label.data()), label.size(), &out);
    if (id && initialState) {
        *initialState = from_rs_sampler_state(out);
    }
    return id;
}

sk_sp<GrAttachment> GrGLGpu::makeStencilAttachment(const GrBackendFormat& colorFormat,
                                                   SkISize dimensions, int numStencilSamples) {
    int sIdx = this->getCompatibleStencilIndex(GrBackendFormats::AsGLFormat(colorFormat));
    if (sIdx < 0) {
        return nullptr;
    }
    auto stencil = GrGLAttachment::MakeStencil(
            this, dimensions, numStencilSamples, this->glCaps().stencilFormats()[sIdx]);
    if (stencil) {
        fStats.incStencilAttachmentCreates();
    }
    return stencil;
}

sk_sp<GrAttachment> GrGLGpu::makeMSAAAttachment(SkISize dimensions, const GrBackendFormat& format,
                                                int numSamples, GrProtected, GrMemoryless) {
    return GrGLAttachment::MakeMSAA(this, dimensions, numSamples,
                                    GrBackendFormats::AsGLFormat(format));
}

sk_sp<GrGpuBuffer> GrGLGpu::onCreateBuffer(size_t size, GrGpuBufferType intendedType,
                                           GrAccessPattern accessPattern) {
    return GrGLBuffer::Make(this, size, intendedType, accessPattern);
}

void GrGLGpu::flushScissor(const GrScissorState& scissorState, int rtHeight,
                           GrSurfaceOrigin rtOrigin) {
    skia_rs_gl_flush_scissor(
            fRustGl, scissorState.enabled(),
            scissorState.enabled() ? to_rs_irect(scissorState.rect()) : SkiaRsGlIRect{0, 0, 0, 0},
            rtHeight, static_cast<int32_t>(rtOrigin));
}

void GrGLGpu::flushScissorRect(const SkIRect& scissor, int rtHeight, GrSurfaceOrigin rtOrigin) {
    skia_rs_gl_flush_scissor_rect(fRustGl, to_rs_irect(scissor), rtHeight,
                                  static_cast<int32_t>(rtOrigin));
}

void GrGLGpu::flushViewport(const SkIRect& viewport, int rtHeight, GrSurfaceOrigin rtOrigin) {
    skia_rs_gl_flush_viewport(fRustGl, to_rs_irect(viewport), rtHeight,
                              static_cast<int32_t>(rtOrigin));
}

void GrGLGpu::invalidateBoundRenderTarget() {
    skia_rs_gl_invalidate_bound_rt(fRustGl);
}

bool GrGLGpu::flushGLState(GrRenderTarget* renderTarget, bool useMultisampleFBO,
                           const GrProgramInfo& programInfo) {
    this->handleDirtyContext();
    sk_sp<GrGLProgram> program = fProgramCache->findOrCreateProgram(this->getContext(), programInfo);
    if (!program) {
        GrCapsDebugf(this->caps(), "Failed to create program!\n");
        return false;
    }
    const GrGLuint programID = program->programID();
    if (program != fHWProgram) {
        fHWProgram = std::move(program);
    }

    auto* glRT = static_cast<GrGLRenderTarget*>(renderTarget);
    const GrPipeline& pipeline = programInfo.pipeline();
    const auto& b = pipeline.getXferProcessor().getBlendInfo();
    const float bc[4] = {
            b.fBlendConstant.fR, b.fBlendConstant.fG, b.fBlendConstant.fB, b.fBlendConstant.fA};

    GrStencilSettings stencil;
    if (programInfo.isStencilEnabled()) {
        SkASSERT(glRT->getStencilAttachment(useMultisampleFBO));
        stencil.reset(*programInfo.userStencilSettings(),
                      pipeline.hasStencilClip(),
                      glRT->numStencilBits(useMultisampleFBO));
    }
    auto fillFace = [](const GrStencilSettings::Face& f) -> GlStencilFaceDesc {
        return {static_cast<uint16_t>(f.fTest), static_cast<uint8_t>(f.fFailOp),
                static_cast<uint8_t>(f.fPassOp), static_cast<int32_t>(f.fRef),
                static_cast<uint32_t>(f.fTestMask), static_cast<uint32_t>(f.fWriteMask)};
    };
    SkiaRsGlStencilDesc sd{};
    sd.disabled = stencil.isDisabled();
    if (!sd.disabled) {
        sd.two_sided = stencil.isTwoSided();
        if (!sd.two_sided) {
            sd.front = fillFace(stencil.singleSidedFace());
        } else {
            sd.front = fillFace(stencil.postOriginCWFace(programInfo.origin()));
            sd.back = fillFace(stencil.postOriginCCWFace(programInfo.origin()));
        }
    }

    const auto& ws = pipeline.getWindowRectsState();
    const int nWin = std::min(ws.numWindows(), int(GrWindowRectangles::kMaxWindows));
    SkiaRsGlIRect winRects[GrWindowRectangles::kMaxWindows];
    for (int i = 0; i < nWin; ++i) { winRects[i] = to_rs_irect(ws.windows().data()[i]); }

    const bool srgbControl = this->glCaps().srgbWriteControl();
    const bool isSRGB = srgbControl && this->caps()->isFormatSRGB(glRT->backendFormat());
    const bool needRtRebind = skia_rs_ganesh_gl_gpu_flush_draw_state(
            fRustGl, programID,
            static_cast<uint8_t>(b.fEquation), static_cast<uint8_t>(b.fSrcBlend),
            static_cast<uint8_t>(b.fDstBlend), bc, b.fWritesColor,
            pipeline.writeSwizzle().asKey(),
            &sd, static_cast<int32_t>(programInfo.origin()),
            glRT->width(), glRT->height(),
            ws.mode() == GrWindowRectsState::Mode::kExclusive,
            winRects, static_cast<size_t>(nWin),
            pipeline.usesConservativeRaster(), pipeline.isWireframe(),
            glRT->uniqueID().asUInt(), useMultisampleFBO,
            glRT->mustRebind(useMultisampleFBO), srgbControl, isSRGB);

    fHWProgram->updateUniforms(renderTarget, programInfo);
    if (needRtRebind) {
        this->flushRenderTarget(glRT, useMultisampleFBO);
    } else if (this->glCaps().shouldQueryImplementationReadSupport(glRT->format())) {
        GrGLint fmt = 0, ty = 0;
        skia_rs_gl_query_impl_color_read(fRustGl, &fmt, &ty);
        this->glCaps().didQueryImplementationReadSupport(glRT->format(), fmt, ty);
    }
    return true;
}

void GrGLGpu::flushProgram(sk_sp<GrGLProgram> program) {
    if (!program) {
        fHWProgram.reset();
        skia_rs_gl_flush_program_id(fRustGl, 0);
        return;
    }
    if (program == fHWProgram) {
        return;
    }
    skia_rs_gl_flush_program_id(fRustGl, program->programID());
    fHWProgram = std::move(program);
}

void GrGLGpu::flushProgram(GrGLuint id) {
    SkASSERT(id);
    fHWProgram.reset();
    skia_rs_gl_flush_program_id(fRustGl, id);
}

void GrGLGpu::didDrawTo(GrRenderTarget* rt) {
    if (skia_rs_gl_is_writing_to_color(fRustGl)) {
        this->didWriteToSurface(rt, kTopLeft_GrSurfaceOrigin, nullptr);
    }
}

GrGLenum GrGLGpu::bindBuffer(GrGpuBufferType type, const GrBuffer* buffer) {
    this->handleDirtyContext();
    if (GrGpuBufferType::kIndex == type) {
        this->bindVertexArray(0);
    }
    bool isCpu = buffer->isCpuBuffer();
    const auto* glBuf = isCpu ? nullptr : static_cast<const GrGLBuffer*>(buffer);
    return skia_rs_gl_bind_buffer(fRustGl, static_cast<uint32_t>(type), isCpu,
                                  glBuf ? glBuf->bufferID() : 0,
                                  glBuf ? glBuf->uniqueID().asUInt() : 0);
}

void GrGLGpu::clear(const GrScissorState& scissor, std::array<float, 4> color,
                    GrRenderTarget* target, bool useMultisampleFBO, GrSurfaceOrigin origin) {
    this->handleDirtyContext();
    auto* glRT = static_cast<GrGLRenderTarget*>(target);
    this->flushRenderTarget(glRT, useMultisampleFBO);
    skia_rs_gl_clear_color_pass(fRustGl, scissor.enabled(),
                                scissor.enabled() ? to_rs_irect(scissor.rect()) : SkiaRsGlIRect{},
                                glRT->height(), static_cast<int32_t>(origin), color.data());
    this->didWriteToSurface(glRT, origin, scissor.enabled() ? &scissor.rect() : nullptr);
}

void GrGLGpu::beginCommandBuffer(GrGLRenderTarget* rt, bool useMultisampleFBO,
                                 const SkIRect& bounds, GrSurfaceOrigin origin,
                                 const GrOpsRenderPass::LoadAndStoreInfo& colorLoadStore,
                                 const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilLoadStore) {
    SkASSERT(!fIsExecutingCommandBuffer_DebugOnly);
    this->handleDirtyContext();
    this->flushRenderTarget(rt, useMultisampleFBO);
    SkDEBUGCODE(fIsExecutingCommandBuffer_DebugOnly = true;)
    if (skia_rs_gl_begin_command_buffer(
                fRustGl, static_cast<int32_t>(origin), rt->height(), to_rs_irect(bounds),
                static_cast<uint32_t>(colorLoadStore.fLoadOp), colorLoadStore.fClearColor.data(),
                static_cast<uint32_t>(stencilLoadStore.fLoadOp),
                static_cast<uint32_t>(stencilLoadStore.fStoreOp))) {
        this->didWriteToSurface(rt, origin, nullptr);
    }
}

void GrGLGpu::endCommandBuffer(GrGLRenderTarget* rt, bool useMultisampleFBO,
                               const GrOpsRenderPass::LoadAndStoreInfo& colorLoadStore,
                               const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilLoadStore) {
    SkASSERT(fIsExecutingCommandBuffer_DebugOnly);
    this->handleDirtyContext();
    if (skia_rs_gl_end_command_buffer(
                fRustGl, rt->uniqueID().asUInt(), useMultisampleFBO,
                rt->isFBO0(useMultisampleFBO), static_cast<uint32_t>(colorLoadStore.fStoreOp),
                static_cast<uint32_t>(stencilLoadStore.fLoadOp),
                static_cast<uint32_t>(stencilLoadStore.fStoreOp))) {
        SkDEBUGCODE(fIsExecutingCommandBuffer_DebugOnly = false;)
    }
}

void GrGLGpu::clearStencilClip(const GrScissorState& scissor, bool insideStencilMask,
                               GrRenderTarget* target, bool useMultisampleFBO,
                               GrSurfaceOrigin origin) {
    this->handleDirtyContext();
    GrAttachment* sb = target->getStencilAttachment(useMultisampleFBO);
    if (!sb) {
        return;
    }
    auto* glRT = static_cast<GrGLRenderTarget*>(target);
    this->flushRenderTarget(glRT, useMultisampleFBO);
    skia_rs_gl_clear_stencil_clip(
            fRustGl, scissor.enabled(),
            scissor.enabled() ? to_rs_irect(scissor.rect()) : SkiaRsGlIRect{}, glRT->height(),
            static_cast<int32_t>(origin), GrBackendFormatStencilBits(sb->backendFormat()),
            insideStencilMask);
}

bool GrGLGpu::readOrTransferPixelsFrom(GrSurface* surface, SkIRect rect,
                                       GrColorType surfaceColorType, GrColorType dstColorType,
                                       void* offsetOrPtr, int rowWidthInPixels) {
    auto format = GrBackendFormats::AsGLFormat(surface->backendFormat());
    auto* rt = static_cast<GrGLRenderTarget*>(surface->asRenderTarget());
    if (!rt && !this->glCaps().isFormatRenderable(format, 1)) {
        return false;
    }
    GrGLenum extFmt = 0, extTy = 0;
    this->glCaps().getReadPixelsFormat(format, surfaceColorType, dstColorType, &extFmt, &extTy);
    if (!extFmt || !extTy) {
        return false;
    }
    if (rt) {
        if (rt->numSamples() > 1 && rt->isFBO0(false)) {
            return false;
        }
        this->flushRenderTarget(rt, false);
    } else {
        this->bindSurfaceFBOForPixelOps(surface, 0, GR_GL_FRAMEBUFFER, kSrc_TempFBOTarget);
        skia_rs_gl_invalidate_bound_rt(fRustGl);
    }
    skia_rs_gl_read_pixels_exec(fRustGl, to_rs_irect(rect), rowWidthInPixels, extFmt, extTy,
                                offsetOrPtr);
    if (!rt) {
        this->unbindSurfaceFBOForPixelOps(surface, 0, GR_GL_FRAMEBUFFER);
    }
    return true;
}

bool GrGLGpu::onReadPixels(GrSurface* surface, SkIRect rect, GrColorType surfaceColorType,
                           GrColorType dstColorType, void* buffer, size_t rowBytes) {
    size_t bpp = GrColorTypeBytesPerPixel(dstColorType);
    int rowW = skia_rs_ganesh_gl_gpu_compute_read_pixels_row_width(rect.width(), rowBytes, bpp);
    skia_rs_gl_unbind_xfer_buffer(fRustGl, static_cast<uint32_t>(GrGpuBufferType::kXferGpuToCpu));
    return this->readOrTransferPixelsFrom(surface, rect, surfaceColorType, dstColorType, buffer,
                                          rowW);
}

GrOpsRenderPass* GrGLGpu::onGetOpsRenderPass(
        GrRenderTarget* rt, bool useMultisampleFBO, GrAttachment*, GrSurfaceOrigin origin,
        const SkIRect& bounds, const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
        const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo,
        const TArray<GrSurfaceProxy*, true>&, GrXferBarrierFlags) {
    if (!fCachedOpsRenderPass) {
        fCachedOpsRenderPass = std::make_unique<GrGLOpsRenderPass>(this);
    }
    if (useMultisampleFBO && rt->numSamples() == 1 &&
        !static_cast<GrGLRenderTarget*>(rt)->ensureDynamicMSAAAttachment()) {
        SkDebugf("WARNING: Failed to make dmsaa attachment. Render pass will be dropped.");
        return nullptr;
    }
    fCachedOpsRenderPass->set(rt, useMultisampleFBO, bounds, origin, colorInfo, stencilInfo);
    return fCachedOpsRenderPass.get();
}

void GrGLGpu::flushRenderTarget(GrGLRenderTarget* target, bool useMultisampleFBO) {
    SkASSERT(target);
    uint32_t uid = target->uniqueID().asUInt();
    if (!skia_rs_gl_is_rt_bound(fRustGl, uid, useMultisampleFBO) ||
        target->mustRebind(useMultisampleFBO)) {
        target->bind(useMultisampleFBO);
#ifdef SK_DEBUG
        if (!this->glCaps().skipErrorChecks() &&
            !this->glCaps().rebindColorAttachmentAfterCheckFramebufferStatus()) {
            GrGLenum st = skia_rs_gl_check_fbo_status(fRustGl, GR_GL_FRAMEBUFFER);
            if (st != GR_GL_FRAMEBUFFER_COMPLETE) {
                SkDebugf("GrGLGpu::flushRenderTargetNoColorWrites glCheckFramebufferStatus %x\n", st);
            }
        }
#endif
        skia_rs_gl_set_bound_rt(fRustGl, uid, useMultisampleFBO);
        this->flushViewport(SkIRect::MakeSize(target->dimensions()), target->height(),
                            kTopLeft_GrSurfaceOrigin);
    }
    if (this->glCaps().srgbWriteControl()) {
        skia_rs_gl_flush_framebuffer_srgb(fRustGl,
                                          this->caps()->isFormatSRGB(target->backendFormat()));
    }
    if (this->glCaps().shouldQueryImplementationReadSupport(target->format())) {
        GrGLint fmt = 0, ty = 0;
        skia_rs_gl_query_impl_color_read(fRustGl, &fmt, &ty);
        this->glCaps().didQueryImplementationReadSupport(target->format(), fmt, ty);
    }
}

GrGLenum GrGLGpu::prepareToDraw(GrPrimitiveType primitiveType) {
    fStats.incNumDraws();
    return skia_rs_gl_prepare_to_draw(fRustGl, static_cast<uint8_t>(primitiveType));
}

void GrGLGpu::onResolveRenderTarget(GrRenderTarget* target, const SkIRect& resolveRect) {
    auto* glRT = static_cast<GrGLRenderTarget*>(target);
    this->resolveRenderFBOs(
            glRT,
            this->glCaps().framebufferResolvesMustBeFullSize()
                    ? SkIRect::MakeSize(glRT->dimensions())
                    : resolveRect,
            ResolveDirection::kMSAAToSingle);
}

void GrGLGpu::resolveRenderFBOs(GrGLRenderTarget* rt, const SkIRect& resolveRect,
                                ResolveDirection resolveDirection,
                                bool invalidateReadBufferAfterBlit) {
    this->handleDirtyContext();
    rt->bindForResolve(resolveDirection);
    bool readIsMsaa = (resolveDirection == ResolveDirection::kMSAAToSingle);
    bool outReadMsaa = false;
    uint32_t discardAtt = 0;
    if (skia_rs_gl_resolve_render_fbos(fRustGl, to_rs_irect(resolveRect), rt->height(),
                                       static_cast<uint8_t>(resolveDirection),
                                       invalidateReadBufferAfterBlit, rt->isFBO0(readIsMsaa),
                                       &outReadMsaa, &discardAtt)) {
        rt->bind(outReadMsaa);
        skia_rs_gl_discard_framebuffer_single(fRustGl, discardAtt);
    }
}

void GrGLGpu::flushBlendAndColorWrite(const skgpu::BlendInfo& b, const skgpu::Swizzle& swizzle) {
    float bc[4] = {b.fBlendConstant.fR, b.fBlendConstant.fG, b.fBlendConstant.fB,
                   b.fBlendConstant.fA};
    skia_rs_gl_flush_blend_and_color_write(
            fRustGl, static_cast<uint8_t>(b.fEquation), static_cast<uint8_t>(b.fSrcBlend),
            static_cast<uint8_t>(b.fDstBlend), bc, b.fWritesColor, swizzle.asKey());
}

void GrGLGpu::bindTexture(int unitIdx, GrSamplerState s, const skgpu::Swizzle&,
                          GrGLTexture* texture) {
    SkASSERT(texture);
    auto* params = texture->parameters();
    uint64_t ts = params->resetTimestamp();
    SkiaRsGlSamplerState ss = to_rs_sampler_state(params->samplerOverriddenState());
    const auto& on = params->nonsamplerState();
    SkiaRsGlNonsamplerState ns{on.fBaseMipMapLevel, on.fMaxMipmapLevel, on.fSwizzleIsRGBA};

    skia_rs_gl_bind_texture(
            fRustGl, unitIdx, texture->target(), texture->textureID(),
            texture->uniqueID().asUInt(), static_cast<uint32_t>(s.filter()),
            static_cast<uint32_t>(s.mipmapMode()), static_cast<uint32_t>(s.wrapModeX()),
            static_cast<uint32_t>(s.wrapModeY()), s.maxAniso(),
            texture->mipmapped() == skgpu::Mipmapped::kYes, texture->maxMipmapLevel(),
            texture->textureType() == GrTextureType::kExternal, &ts, &ss, &ns);

    GrGLTextureParameters::SamplerOverriddenState newS = from_rs_sampler_state(ss);
    GrGLTextureParameters::NonsamplerState newN;
    newN.fBaseMipMapLevel = ns.base_mipmap_level;
    newN.fMaxMipmapLevel = ns.max_mipmap_level;
    newN.fSwizzleIsRGBA = ns.swizzle_is_rgba;
    params->set(&newS, newN, ts);
}

void GrGLGpu::onResetTextureBindings() { skia_rs_gl_reset_texture_bindings(fRustGl); }
void GrGLGpu::setTextureUnit(int unit) { skia_rs_gl_set_texture_unit(fRustGl, unit); }

static inline bool can_blit_framebuffer_for_copy_surface(const GrSurface* dst, const GrSurface* src,
                                                         const SkIRect& srcRect,
                                                         const SkIRect& dstRect,
                                                         const GrGLCaps& caps) {
    int dstS = dst->asRenderTarget() ? dst->asRenderTarget()->numSamples() : 0;
    int srcS = src->asRenderTarget() ? src->asRenderTarget()->numSamples() : 0;
    const auto* dstT = static_cast<const GrGLTexture*>(dst->asTexture());
    const auto* srcT = static_cast<const GrGLTexture*>(src->asTexture());
    GrTextureType dt = dstT ? dstT->textureType() : GrTextureType::kNone;
    GrTextureType st = srcT ? srcT->textureType() : GrTextureType::kNone;
    return caps.canCopyAsBlit(GrBackendFormats::AsGLFormat(dst->backendFormat()), dstS,
                              dstT ? &dt : nullptr,
                              GrBackendFormats::AsGLFormat(src->backendFormat()), srcS,
                              srcT ? &st : nullptr, src->getBoundsRect(), true, srcRect, dstRect);
}

static inline bool can_copy_texsubimage(const GrSurface* dst, const GrSurface* src,
                                        const GrGLCaps& caps) {
    auto hasMsaaRb = [&](const GrSurface* s) {
        const auto* rt = static_cast<const GrGLRenderTarget*>(s->asRenderTarget());
        return rt && skia_rs_ganesh_gl_gpu_rt_has_msaa_render_buffer(
                             rt->numSamples(), caps.usesMSAARenderBuffers(), rt->isFBO0(true));
    };
    const auto* dstT = static_cast<const GrGLTexture*>(dst->asTexture());
    const auto* srcT = static_cast<const GrGLTexture*>(src->asTexture());
    GrTextureType dt = dstT ? dstT->textureType() : GrTextureType::kNone;
    GrTextureType st = srcT ? srcT->textureType() : GrTextureType::kNone;
    return caps.canCopyTexSubImage(GrBackendFormats::AsGLFormat(dst->backendFormat()),
                                   hasMsaaRb(dst), dstT ? &dt : nullptr,
                                   GrBackendFormats::AsGLFormat(src->backendFormat()),
                                   hasMsaaRb(src), srcT ? &st : nullptr);
}

void GrGLGpu::bindSurfaceFBOForPixelOps(GrSurface* surface, int mipLevel, GrGLenum fboTarget,
                                        TempFBOTarget tempFBOTarget) {
    auto* rt = static_cast<GrGLRenderTarget*>(surface->asRenderTarget());
    if (!rt || mipLevel > 0) {
        auto* tex = static_cast<GrGLTexture*>(surface->asTexture());
        skia_rs_gl_bind_temp_fbo_for_tex(fRustGl, tempFBOTarget == kSrc_TempFBOTarget, fboTarget,
                                         tex->target(), tex->textureID(), mipLevel);
        if (mipLevel == 0) {
            tex->baseLevelWasBoundToFBO();
        }
    } else {
        rt->bindForPixelOps(fboTarget);
    }
}

void GrGLGpu::unbindSurfaceFBOForPixelOps(GrSurface* surface, int mipLevel, GrGLenum fboTarget) {
    if (mipLevel > 0 || !surface->asRenderTarget()) {
        skia_rs_gl_unbind_temp_fbo(fRustGl, fboTarget,
                                   static_cast<GrGLTexture*>(surface->asTexture())->target());
    }
}

void GrGLGpu::bindFramebuffer(GrGLenum target, GrGLuint fboid) {
    skia_rs_gl_bind_framebuffer(fRustGl, target, fboid);
}

void GrGLGpu::deleteFramebuffer(GrGLuint fboid) {
    this->handleDirtyContext();
    skia_rs_gl_delete_framebuffer(fRustGl, fboid);
}

bool GrGLGpu::onCopySurface(GrSurface* dst, const SkIRect& dstRect, GrSurface* src,
                            const SkIRect& srcRect, GrSamplerState::Filter filter) {
    bool scaling = dstRect.size() != srcRect.size();
    auto plan = skia_rs_ganesh_gl_gpu_plan_copy_surface(
            SkToBool(dst->asRenderTarget()), scaling,
            this->glCaps().canCopyAsDraw(GrBackendFormats::AsGLFormat(dst->backendFormat()),
                                         SkToBool(src->asTexture()), scaling),
            !scaling && can_copy_texsubimage(dst, src, this->glCaps()),
            can_blit_framebuffer_for_copy_surface(dst, src, srcRect, dstRect, this->glCaps()));
    for (size_t i = 0; i < plan.count; ++i) {
        if (plan.steps[i] == 1) {
            auto* dstRT = dst->asRenderTarget();
            if (this->copySurfaceAsDraw(dst, dstRT && dstRT->numSamples() > 1, src, srcRect,
                                        dstRect, filter)) {
                return true;
            }
        } else if (plan.steps[i] == 2) {
            this->copySurfaceAsCopyTexSubImage(dst, src, srcRect, dstRect.topLeft());
            return true;
        } else if (plan.steps[i] == 3) {
            return this->copySurfaceAsBlitFramebuffer(dst, src, srcRect, dstRect, filter);
        }
    }
    return false;
}

static bool compile_and_link_internal_prog(GrGLGpu* gpu, GrGLuint* progID,
                                           const std::string& vsSkSL, const std::string& fsSkSL) {
    *progID = skia_rs_gl_program_create(gpu->rustGl(), false, false);
    if (!*progID) {
        return false;
    }
    auto* errH = gpu->getContext()->priv().getShaderErrorHandler();
    const auto* sc = gpu->caps()->shaderCaps();
    SkSL::NativeShader glsl[kGrShaderTypeCount];
    SkSL::ProgramSettings settings;
    SkSL::Program::Interface iface;
    auto compile = [&](SkSL::ProgramKind kind, const std::string& src, int idx, GrGLenum ty) {
        skgpu::SkSLToGLSL(sc, src, kind, settings, &glsl[idx], &iface, errH);
        return GrGLCompileAndAttachShader(gpu->glContext(), *progID, ty, glsl[idx], false,
                                          gpu->pipelineBuilder()->stats(), errH);
    };
    GrGLuint shaders[2] = {0, 0};
    shaders[0] = compile(SkSL::ProgramKind::kVertex, vsSkSL, kVertex_GrShaderType, GR_GL_VERTEX_SHADER);
    if (!shaders[0]) {
        skia_rs_gl_program_delete(gpu->rustGl(), *progID);
        *progID = 0;
        return false;
    }
    shaders[1] = compile(SkSL::ProgramKind::kFragment, fsSkSL, kFragment_GrShaderType,
                         GR_GL_FRAGMENT_SHADER);
    if (!shaders[1]) {
        skia_rs_gl_cleanup_shaders(gpu->rustGl(), shaders, 1);
        skia_rs_gl_program_delete(gpu->rustGl(), *progID);
        *progID = 0;
        return false;
    }
    const std::string* sksl[kGrShaderTypeCount] = {&vsSkSL, &fsSkSL};
    skia_rs_gl_program_link(gpu->rustGl(), *progID);
    bool linked = GrGLCheckLinkStatus(gpu, *progID, false, errH, sksl, glsl);
    skia_rs_gl_cleanup_shaders(gpu->rustGl(), shaders, 2);
    if (!linked) {
        skia_rs_gl_program_delete(gpu->rustGl(), *progID);
        *progID = 0;
    }
    return linked;
}

bool GrGLGpu::createCopyProgram(GrTexture* srcTex) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    int progIdx = TextureToCopyProgramIdx(srcTex);
    const GrShaderCaps* sc = this->caps()->shaderCaps();
    if (!fCopyProgramArrayBuffer) {
        static const GrGLfloat vdata[] = {0, 0, 0, 1, 1, 0, 1, 1};
        fCopyProgramArrayBuffer =
                GrGLBuffer::Make(this, sizeof(vdata), GrGpuBufferType::kVertex, kStatic_GrAccessPattern);
        if (!fCopyProgramArrayBuffer ||
            !fCopyProgramArrayBuffer->updateData(vdata, 0, sizeof(vdata), false)) {
            fCopyProgramArrayBuffer.reset();
            return false;
        }
    }
    GrShaderVar aV("a_vertex", SkSLType::kHalf2, GrShaderVar::TypeModifier::In);
    GrShaderVar uTC("u_texCoordXform", SkSLType::kHalf4, GrShaderVar::TypeModifier::Uniform);
    GrShaderVar uPos("u_posXform", SkSLType::kHalf4, GrShaderVar::TypeModifier::Uniform);
    GrShaderVar uTex("u_texture", SkSLCombinedSamplerTypeForTextureType(srcTex->textureType()));
    GrShaderVar vTC("v_texCoord", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out);
    SkString vs, fs;
    if (sc->fNoPerspectiveInterpolationSupport) {
        if (const char* ext = sc->noperspectiveInterpolationExtensionString()) {
            vs.appendf("#extension %s : require\n", ext);
            fs.appendf("#extension %s : require\n", ext);
        }
        vTC.addModifier("noperspective");
    }
    for (GrShaderVar* v : {&aV, &uTC, &uPos, &vTC}) { v->appendDecl(sc, &vs); vs.append(";"); }
    const uint8_t* ptr = nullptr;
    size_t len = 0;
    skia_rs_ganesh_gl_gpu_copy_program_sksl_body(false, &ptr, &len);
    vs.append(reinterpret_cast<const char*>(ptr), len);
    vTC.setTypeModifier(GrShaderVar::TypeModifier::In);
    for (GrShaderVar* v : {&vTC, &uTex}) { v->appendDecl(sc, &fs); fs.append(";"); }
    skia_rs_ganesh_gl_gpu_copy_program_sksl_body(true, &ptr, &len);
    fs.append(reinterpret_cast<const char*>(ptr), len);

    auto& cp = fCopyPrograms[progIdx];
    if (!compile_and_link_internal_prog(this, &cp.fProgram,
                                        std::string(vs.c_str(), vs.size()),
                                        std::string(fs.c_str(), fs.size()))) {
        return false;
    }
    cp.fTextureUniform = skia_rs_gl_program_get_uniform_loc(fRustGl, cp.fProgram, "u_texture");
    cp.fPosXformUniform = skia_rs_gl_program_get_uniform_loc(fRustGl, cp.fProgram, "u_posXform");
    cp.fTexCoordXformUniform =
            skia_rs_gl_program_get_uniform_loc(fRustGl, cp.fProgram, "u_texCoordXform");
    skia_rs_gl_program_bind_attrib(fRustGl, cp.fProgram, 0, "a_vertex");
    return true;
}

bool GrGLGpu::createMipmapProgram(int progIdx) {
    int numTaps = skia_rs_ganesh_gl_gpu_mipmap_program_num_taps(progIdx);
    const GrShaderCaps* sc = this->caps()->shaderCaps();
    GrShaderVar aV("a_vertex", SkSLType::kHalf2, GrShaderVar::TypeModifier::In);
    GrShaderVar uTC("u_texCoordXform", SkSLType::kHalf4, GrShaderVar::TypeModifier::Uniform);
    GrShaderVar uTex("u_texture", SkSLType::kTexture2DSampler);
    auto vTC = std::to_array<GrShaderVar>({
            GrShaderVar("v_texCoord0", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out),
            GrShaderVar("v_texCoord1", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out),
            GrShaderVar("v_texCoord2", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out),
            GrShaderVar("v_texCoord3", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out),
    });
    SkString vs, fs;
    if (sc->fNoPerspectiveInterpolationSupport) {
        if (const char* ext = sc->noperspectiveInterpolationExtensionString()) {
            vs.appendf("#extension %s : require\n", ext);
            fs.appendf("#extension %s : require\n", ext);
        }
        for (auto& v : vTC) { v.addModifier("noperspective"); }
    }
    aV.appendDecl(sc, &vs); vs.append(";");
    uTC.appendDecl(sc, &vs); vs.append(";");
    for (int i = 0; i < numTaps; ++i) { vTC[i].appendDecl(sc, &vs); vs.append(";"); }
    const uint8_t* ptr = nullptr;
    size_t len = 0;
    skia_rs_ganesh_gl_gpu_mipmap_program_sksl_body(progIdx, false, &ptr, &len);
    vs.append(reinterpret_cast<const char*>(ptr), len);
    for (int i = 0; i < numTaps; ++i) {
        vTC[i].setTypeModifier(GrShaderVar::TypeModifier::In);
        vTC[i].appendDecl(sc, &fs);
        fs.append(";");
    }
    uTex.appendDecl(sc, &fs); fs.append(";");
    skia_rs_ganesh_gl_gpu_mipmap_program_sksl_body(progIdx, true, &ptr, &len);
    fs.append(reinterpret_cast<const char*>(ptr), len);

    auto& mp = fMipmapPrograms[progIdx];
    if (!compile_and_link_internal_prog(this, &mp.fProgram,
                                        std::string(vs.c_str(), vs.size()),
                                        std::string(fs.c_str(), fs.size()))) {
        return false;
    }
    mp.fTextureUniform = skia_rs_gl_program_get_uniform_loc(fRustGl, mp.fProgram, "u_texture");
    mp.fTexCoordXformUniform =
            skia_rs_gl_program_get_uniform_loc(fRustGl, mp.fProgram, "u_texCoordXform");
    skia_rs_gl_program_bind_attrib(fRustGl, mp.fProgram, 0, "a_vertex");
    return true;
}

bool GrGLGpu::copySurfaceAsDraw(GrSurface* dst, bool drawToMultisampleFBO, GrSurface* src,
                                const SkIRect& srcRect, const SkIRect& dstRect,
                                GrSamplerState::Filter filter) {
    auto* srcTex = static_cast<GrGLTexture*>(src->asTexture());
    if (!srcTex) {
        return false;
    }
    this->bindTexture(0, filter, skgpu::Swizzle::RGBA(), srcTex);
    if (auto* dstRT = static_cast<GrGLRenderTarget*>(dst->asRenderTarget())) {
        this->flushRenderTarget(dstRT, drawToMultisampleFBO);
    } else {
        if (!this->glCaps().isFormatRenderable(srcTex->format(), 1)) {
            return false;
        }
        this->bindSurfaceFBOForPixelOps(dst, 0, GR_GL_FRAMEBUFFER, kDst_TempFBOTarget);
        skia_rs_gl_invalidate_bound_rt(fRustGl);
    }
    int progIdx = TextureToCopyProgramIdx(srcTex);
    if (!fCopyPrograms[progIdx].fProgram && !this->createCopyProgram(srcTex)) {
        return false;
    }
    this->flushViewport(SkIRect::MakeSize(dst->dimensions()), dst->height(), kTopLeft_GrSurfaceOrigin);
    this->flushProgram(fCopyPrograms[progIdx].fProgram);
    fHWVertexArrayState.setVertexArrayID(this, 0);
    auto* attribs = fHWVertexArrayState.bindInternalVertexArray(this);
    attribs->enableVertexArrays(this, 1);
    attribs->set(this, 0, fCopyProgramArrayBuffer.get(), kFloat2_GrVertexAttribType,
                 SkSLType::kFloat2, 2 * sizeof(GrGLfloat), 0);

    auto xf = skia_rs_ganesh_gl_gpu_compute_copy_as_draw_xforms(
            dst->width(), dst->height(), to_rs_irect(dstRect), src->width(), src->height(),
            to_rs_irect(srcRect), srcTex->textureType() == GrTextureType::kRectangle);
    const auto& cp = fCopyPrograms[progIdx];
    skia_rs_gl_set_uniform_f(fRustGl, cp.fPosXformUniform, 4, xf.pos_xform[0], xf.pos_xform[1],
                             xf.pos_xform[2], xf.pos_xform[3]);
    skia_rs_gl_set_uniform_f(fRustGl, cp.fTexCoordXformUniform, 4, xf.tex_coord_xform[0],
                             xf.tex_coord_xform[1], xf.tex_coord_xform[2], xf.tex_coord_xform[3]);
    skia_rs_gl_set_uniform_i(fRustGl, cp.fTextureUniform, 1, 0, 0, 0, 0);

    this->flushBlendAndColorWrite(skgpu::BlendInfo(), skgpu::Swizzle::RGBA());
    skia_rs_gl_flush_conservative_raster(fRustGl, false);
    skia_rs_gl_flush_wireframe(fRustGl, false);
    skia_rs_gl_flush_scissor_test(fRustGl, false);
    skia_rs_gl_disable_window_rectangles(fRustGl);
    skia_rs_gl_disable_stencil(fRustGl);
    if (this->glCaps().srgbWriteControl()) {
        skia_rs_gl_flush_framebuffer_srgb(fRustGl, true);
    }
    skia_rs_gl_draw_arrays_raw(fRustGl, GR_GL_TRIANGLE_STRIP, 0, 4);
    this->unbindSurfaceFBOForPixelOps(dst, 0, GR_GL_FRAMEBUFFER);
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
    return true;
}

void GrGLGpu::copySurfaceAsCopyTexSubImage(GrSurface* dst, GrSurface* src, const SkIRect& srcRect,
                                           const SkIPoint& dstPoint) {
    this->bindSurfaceFBOForPixelOps(src, 0, GR_GL_FRAMEBUFFER, kSrc_TempFBOTarget);
    auto* dstTex = static_cast<GrGLTexture*>(dst->asTexture());
    skia_rs_gl_copy_tex_sub_image_2d(fRustGl, dstTex->target(), dstTex->textureID(),
                                     dstPoint.fX, dstPoint.fY, to_rs_irect(srcRect));
    this->unbindSurfaceFBOForPixelOps(src, 0, GR_GL_FRAMEBUFFER);
    SkIRect dstRect = SkIRect::MakeXYWH(dstPoint.fX, dstPoint.fY, srcRect.width(), srcRect.height());
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

bool GrGLGpu::copySurfaceAsBlitFramebuffer(GrSurface* dst, GrSurface* src, const SkIRect& srcRect,
                                           const SkIRect& dstRect, GrSamplerState::Filter filter) {
    if (dst == src && SkIRect::Intersects(dstRect, srcRect)) {
        return false;
    }
    this->bindSurfaceFBOForPixelOps(dst, 0, GR_GL_DRAW_FRAMEBUFFER, kDst_TempFBOTarget);
    this->bindSurfaceFBOForPixelOps(src, 0, GR_GL_READ_FRAMEBUFFER, kSrc_TempFBOTarget);
    skia_rs_gl_blit_framebuffer_copy(fRustGl, to_rs_irect(srcRect), to_rs_irect(dstRect),
                                     static_cast<uint32_t>(filter));
    this->unbindSurfaceFBOForPixelOps(dst, 0, GR_GL_DRAW_FRAMEBUFFER);
    this->unbindSurfaceFBOForPixelOps(src, 0, GR_GL_READ_FRAMEBUFFER);
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
    return true;
}

bool GrGLGpu::onRegenerateMipMapLevels(GrTexture* texture) {
    using RMT = GrGLCaps::RegenerateMipmapType;
    auto* glTex = static_cast<GrGLTexture*>(texture);
    if (GR_GL_TEXTURE_2D != glTex->target()) {
        return false;
    }
    if (!this->glCaps().doManualMipmapping() ||
        !this->glCaps().isFormatRenderable(glTex->format(), 1)) {
        skia_rs_gl_generate_mipmap(fRustGl, glTex->target(), glTex->textureID());
        return true;
    }
    int w = texture->width(), h = texture->height();
    int levelCount = SkMipmap::ComputeLevelCount(w, h) + 1;
    uint32_t fbo = skia_rs_gl_ensure_temp_dst_fbo(fRustGl);
    skia_rs_gl_bind_framebuffer(fRustGl, GR_GL_FRAMEBUFFER, fbo);
    skia_rs_gl_invalidate_bound_rt(fRustGl);

    this->setTextureUnit(0);
    this->bindTexture(0, GrSamplerState::Filter::kLinear, skgpu::Swizzle::RGBA(), glTex);
    if (!fMipmapProgramArrayBuffer) {
        static const GrGLfloat vdata[] = {0, 0, 0, 1, 1, 0, 1, 1};
        fMipmapProgramArrayBuffer =
                GrGLBuffer::Make(this, sizeof(vdata), GrGpuBufferType::kVertex, kStatic_GrAccessPattern);
        if (!fMipmapProgramArrayBuffer ||
            !fMipmapProgramArrayBuffer->updateData(vdata, 0, sizeof(vdata), false)) {
            fMipmapProgramArrayBuffer.reset();
            return false;
        }
    }
    fHWVertexArrayState.setVertexArrayID(this, 0);
    auto* attribs = fHWVertexArrayState.bindInternalVertexArray(this);
    attribs->enableVertexArrays(this, 1);
    attribs->set(this, 0, fMipmapProgramArrayBuffer.get(), kFloat2_GrVertexAttribType,
                 SkSLType::kFloat2, 2 * sizeof(GrGLfloat), 0);

    this->flushBlendAndColorWrite(skgpu::BlendInfo(), skgpu::Swizzle::RGBA());
    skia_rs_gl_flush_scissor_test(fRustGl, false);
    skia_rs_gl_disable_window_rectangles(fRustGl);
    skia_rs_gl_disable_stencil(fRustGl);

    std::unique_ptr<GrSemaphore> sem;
    for (GrGLint lvl = 1; lvl < levelCount; ++lvl) {
        int idx = TextureSizeToMipmapProgramIdx(w, h);
        if (!fMipmapPrograms[idx].fProgram && !this->createMipmapProgram(idx)) {
            glTex->textureParamsModified();
            return false;
        }
        this->flushProgram(fMipmapPrograms[idx].fProgram);
        if (this->glCaps().regenerateMipmapType() == RMT::kBasePlusSync && lvl > 1) {
            this->waitSemaphore(sem.get());
            sem.reset();
        }
        float xf[4];
        skia_rs_ganesh_gl_gpu_compute_mipmap_texcoord_xform(w, h, xf);
        skia_rs_gl_set_uniform_f(fRustGl, fMipmapPrograms[idx].fTexCoordXformUniform, 4,
                                 xf[0], xf[1], xf[2], xf[3]);
        skia_rs_gl_set_uniform_i(fRustGl, fMipmapPrograms[idx].fTextureUniform, 1, 0, 0, 0, 0);
        skia_rs_gl_tex_parameteri(fRustGl, GR_GL_TEXTURE_2D, GR_GL_TEXTURE_BASE_LEVEL, lvl - 1);
        if (this->glCaps().regenerateMipmapType() == RMT::kBasePlusMaxLevel) {
            skia_rs_gl_tex_parameteri(fRustGl, GR_GL_TEXTURE_2D, GR_GL_TEXTURE_MAX_LEVEL, lvl - 1);
        }
        skia_rs_gl_fbo_attach_tex2d(fRustGl, GR_GL_TEXTURE_2D, glTex->textureID(), lvl, 1);
        w = std::max(1, w / 2);
        h = std::max(1, h / 2);
        this->flushViewport(SkIRect::MakeWH(w, h), h, kTopLeft_GrSurfaceOrigin);
        skia_rs_gl_draw_arrays_raw(fRustGl, GR_GL_TRIANGLE_STRIP, 0, 4);
        if (this->glCaps().regenerateMipmapType() == RMT::kBasePlusSync && lvl < levelCount - 1) {
            sem = this->makeSemaphore(true);
            this->insertSemaphore(sem.get());
        }
    }
    skia_rs_gl_fbo_attach_tex2d(fRustGl, GR_GL_TEXTURE_2D, 0, 0, 1);
    auto ns = glTex->parameters()->nonsamplerState();
    auto post = skia_rs_ganesh_gl_gpu_plan_manual_mipmap_post_levels(
            levelCount, static_cast<uint32_t>(this->glCaps().regenerateMipmapType()));
    ns.fBaseMipMapLevel = post.base_mipmap_level;
    if (post.update_max_mipmap_level) {
        ns.fMaxMipmapLevel = post.max_mipmap_level;
    }
    glTex->parameters()->set(nullptr, ns, skia_rs_gl_reset_timestamp(fRustGl));
    return true;
}

void GrGLGpu::xferBarrier(GrRenderTarget* rt, GrXferBarrierType type) {
    if (type == kTexture_GrXferBarrierType) {
        if (static_cast<GrGLRenderTarget*>(rt)->requiresManualMSAAResolve()) {
            return;
        }
        skia_rs_gl_xfer_barrier(fRustGl, false);
    } else if (type == kBlend_GrXferBarrierType) {
        skia_rs_gl_xfer_barrier(fRustGl, true);
    }
}

GrBackendTexture GrGLGpu::onCreateBackendTexture(SkISize dimensions, const GrBackendFormat& format,
                                                 GrRenderable renderable,
                                                 skgpu::Mipmapped mipmapped,
                                                 GrProtected isProtected, std::string_view label) {
    this->handleDirtyContext();
    if (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent()) {
        return {};
    }
    GrGLFormat glFmt = GrBackendFormats::AsGLFormat(format);
    if (glFmt == GrGLFormat::kUnknown) {
        return {};
    }
    int numLevels = (mipmapped == skgpu::Mipmapped::kYes)
                            ? SkMipmap::ComputeLevelCount(dimensions) + 1
                            : 1;
    GrGLTextureInfo info;
    info.fTarget = skia_rs_ganesh_gl_gpu_plan_create_texture_target(
            static_cast<uint32_t>(format.textureType()),
            mipmapped == skgpu::Mipmapped::kYes ? 2 : 1,
            this->glCaps().rectangleTextureSupport());
    if (info.fTarget == 0) {
        return {};
    }
    info.fProtected = skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                       this->glCaps().strictProtectedness());
    info.fFormat = GrGLFormatToEnum(glFmt);
    GrGLTextureParameters::SamplerOverriddenState initialState;
    info.fID = this->createTexture(dimensions, glFmt, info.fTarget, renderable, &initialState,
                                   numLevels, info.fProtected, label);
    if (!info.fID) {
        return {};
    }
    skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, info.fTarget, 0);
    auto params = sk_make_sp<GrGLTextureParameters>();
    params->set(&initialState, GrGLTextureParameters::NonsamplerState(),
                skia_rs_gl_reset_timestamp(fRustGl));
    return GrBackendTextures::MakeGL(dimensions.width(), dimensions.height(), mipmapped, info,
                                     std::move(params), label);
}

bool GrGLGpu::onClearBackendTexture(const GrBackendTexture& backendTexture,
                                    sk_sp<skgpu::RefCntedCallback>,
                                    std::array<float, 4> color) {
    this->handleDirtyContext();
    GrGLTextureInfo info;
    SkAssertResult(GrBackendTextures::GetGLTextureInfo(backendTexture, &info));
    int numLevels = backendTexture.hasMipmaps()
                            ? SkMipmap::ComputeLevelCount(backendTexture.width(),
                                                          backendTexture.height()) + 1
                            : 1;
    skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, info.fTarget, info.fID);
    if (numLevels && this->glCaps().mipmapLevelControlSupport()) {
        reset_mipmap_levels_if_needed(this, get_gl_texture_params(backendTexture).get(),
                                      info.fTarget, numLevels - 1);
    }
    bool ok = this->uploadColorToTex(GrGLFormatFromGLEnum(info.fFormat),
                                     backendTexture.dimensions(), info.fTarget, color,
                                     (1u << numLevels) - 1);
    skia_rs_gl_bind_texture_to_scratch_unit(fRustGl, info.fTarget, 0);
    return ok;
}

void GrGLGpu::onDeleteBackendTexture(const GrBackendTexture& tex) {
    GrGLTextureInfo info;
    if (GrBackendTextures::GetGLTextureInfo(tex, &info)) {
        skia_rs_gl_delete_texture(fRustGl, info.fID);
    }
}

bool GrGLGpu::compile(const GrProgramDesc& desc, const GrProgramInfo& programInfo) {
    GrThreadSafePipelineBuilder::Stats::ProgramCacheResult stat;
    return fProgramCache->findOrCreateProgram(this->getContext(), desc, programInfo, &stat) &&
           stat != GrThreadSafePipelineBuilder::Stats::ProgramCacheResult::kHit;
}

#if defined(GPU_TEST_UTILS)
bool GrGLGpu::isTestingOnlyBackendTexture(const GrBackendTexture& tex) const {
    GrGLTextureInfo info;
    return GrBackendTextures::GetGLTextureInfo(tex, &info) &&
           skia_rs_gl_is_texture(fRustGl, info.fID);
}

GrBackendRenderTarget GrGLGpu::createTestingOnlyBackendRenderTarget(SkISize dimensions,
                                                                    GrColorType colorType,
                                                                    int sampleCnt,
                                                                    GrProtected isProtected) {
    if (dimensions.width() > this->caps()->maxRenderTargetSize() ||
        dimensions.height() > this->caps()->maxRenderTargetSize() ||
        (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent())) {
        return {};
    }
    this->handleDirtyContext();
    auto format = this->glCaps().getFormatFromColorType(colorType);
    sampleCnt = this->glCaps().getRenderTargetSampleCount(sampleCnt, format);
    uint32_t storageKind = skia_rs_ganesh_gl_gpu_plan_testing_rt_storage(
            sampleCnt, this->glCaps().usesMSAARenderBuffers(), static_cast<uint32_t>(format),
            this->glCaps().getRenderbufferInternalFormat(GrGLFormat::kBGRA8));
    if (storageKind == 0) {
        return {};
    }
    bool useTex = (storageKind == 2);
    bool avoidStencil = this->glCaps().avoidStencilBuffers();
    int sIdx = avoidStencil ? -1 : this->getCompatibleStencilIndex(format);
    if (!avoidStencil && sIdx < 0) {
        return {};
    }
    GrGLuint colorID = 0, stencilID = 0;
    GrGLFramebufferInfo info{0, GrGLFormatToEnum(format),
                             skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                              this->glCaps().strictProtectedness())};
    auto cleanup = [&](bool saveFBO = false) {
        if (colorID) {
            if (useTex) { skia_rs_gl_delete_texture(fRustGl, colorID); }
            else { skia_rs_gl_delete_renderbuffer(fRustGl, colorID); }
        }
        if (stencilID) { skia_rs_gl_delete_renderbuffer(fRustGl, stencilID); }
        if (!saveFBO && info.fFBOID) { this->deleteFramebuffer(info.fFBOID); }
    };
    this->invalidateBoundRenderTarget();
    info.fFBOID = skia_rs_gl_gen_and_bind_fbo(fRustGl);
    if (!info.fFBOID) {
        return {};
    }
    if (useTex) {
        GrGLTextureParameters::SamplerOverriddenState init;
        colorID = this->createTexture(dimensions, format, GR_GL_TEXTURE_2D, GrRenderable::kYes,
                                      &init, 1, info.fProtected, "Skia");
        if (!colorID) { cleanup(); return {}; }
        skia_rs_gl_fbo_attach_tex2d(fRustGl, GR_GL_TEXTURE_2D, colorID, 0, sampleCnt);
    } else {
        colorID = skia_rs_gl_create_attachment_rb(
                fRustGl, false, sampleCnt, this->glCaps().getRenderbufferInternalFormat(format),
                dimensions.width(), dimensions.height());
        if (!colorID) { cleanup(); return {}; }
        skia_rs_gl_fbo_attach_rb(fRustGl, GR_GL_COLOR_ATTACHMENT0, colorID);
    }
    if (!avoidStencil) {
        auto sFmt = this->glCaps().stencilFormats()[sIdx];
        stencilID = skia_rs_gl_create_attachment_rb(
                fRustGl, true, sampleCnt, GrGLFormatToEnum(sFmt),
                dimensions.width(), dimensions.height());
        if (!stencilID) { cleanup(); return {}; }
        skia_rs_gl_fbo_attach_rb(fRustGl, GR_GL_STENCIL_ATTACHMENT, stencilID);
        if (GrGLFormatIsPackedDepthStencil(sFmt)) {
            skia_rs_gl_fbo_attach_rb(fRustGl, GR_GL_DEPTH_ATTACHMENT, stencilID);
        }
    }
    this->bindFramebuffer(GR_GL_FRAMEBUFFER, 0);
    cleanup(/*saveFBO=*/true);
    this->bindFramebuffer(GR_GL_FRAMEBUFFER, info.fFBOID);
    if (skia_rs_gl_check_fbo_status(fRustGl, GR_GL_FRAMEBUFFER) != GR_GL_FRAMEBUFFER_COMPLETE) {
        this->deleteFramebuffer(info.fFBOID);
        return {};
    }
    int stencilBits = avoidStencil ? 0 : SkToInt(GrGLFormatStencilBits(this->glCaps().stencilFormats()[sIdx]));
    return GrBackendRenderTargets::MakeGL(dimensions.width(), dimensions.height(), sampleCnt,
                                          stencilBits, info);
}

void GrGLGpu::deleteTestingOnlyBackendRenderTarget(const GrBackendRenderTarget& backendRT) {
    GrGLFramebufferInfo info;
    if (GrBackendRenderTargets::GetGLFramebufferInfo(backendRT, &info) && info.fFBOID) {
        this->deleteFramebuffer(info.fFBOID);
    }
}
#endif

GrGLAttribArrayState* GrGLGpu::HWVertexArrayState::bindInternalVertexArray(GrGLGpu* gpu,
                                                                           const GrBuffer* ibuf) {
    if (gpu->glCaps().isCoreProfile()) {
        if (!fCoreProfileVertexArray) {
            GrGLuint arrayID = 0;
            GR_GL_CALL(gpu->glInterface(), GenVertexArrays(1, &arrayID));
            fCoreProfileVertexArray =
                    std::make_unique<GrGLVertexArray>(arrayID, gpu->glCaps().maxVertexAttributes());
        }
        return ibuf ? fCoreProfileVertexArray->bindWithIndexBuffer(gpu, ibuf)
                    : fCoreProfileVertexArray->bind(gpu);
    }
    if (ibuf) {
        gpu->bindBuffer(GrGpuBufferType::kIndex, ibuf);
    } else {
        this->setVertexArrayID(gpu, 0);
    }
    int attrCount = gpu->glCaps().maxVertexAttributes();
    if (fDefaultVertexArrayAttribState.count() != attrCount) {
        fDefaultVertexArrayAttribState.resize(attrCount);
    }
    return &fDefaultVertexArrayAttribState;
}

void GrGLGpu::addFinishedCallback(skgpu::AutoCallback callback,
                                  std::optional<GrTimerQuery> timerQuery) {
    fFinishCallbacks.add(std::move(callback), timerQuery ? static_cast<GrGLint>(timerQuery->query) : 0);
}

void GrGLGpu::flush(FlushType flushType) {
    skia_rs_gl_flush(fRustGl, flushType == FlushType::kForce);
}

void GrGLGpu::prepareSurfacesForBackendAccessAndStateUpdates(
        SkSpan<GrSurfaceProxy*> proxies, SkSurfaces::BackendSurfaceAccess access,
        const skgpu::MutableTextureState*) {
    if (proxies.size() == 1 && proxies[0]->asRenderTargetProxy() &&
        proxies[0]->asRenderTargetProxy()->glRTFBOIDIs0() &&
        access == SkSurfaces::BackendSurfaceAccess::kPresent &&
        this->glCaps().bindDefaultFramebufferOnPresent()) {
        this->bindFramebuffer(GR_GL_DRAW_FRAMEBUFFER, 0);
    }
}

bool GrGLGpu::onSubmitToGpu(const GrSubmitInfo& info) {
    auto plan = skia_rs_ganesh_gl_gpu_plan_submit_to_gpu(
            info.fSync == GrSyncCpu::kYes, !fFinishCallbacks.empty(),
            this->glCaps().fenceSyncSupport(), this->glCaps().skipErrorChecks());
    if (plan.finish_and_call_all_callbacks) {
        this->finishOutstandingGpuWork();
        fFinishCallbacks.callAll(true);
    } else if (plan.flush_and_check_callbacks) {
        this->flush();
        fFinishCallbacks.check();
    }
    if (plan.clear_errors_and_check_oom) {
        this->clearErrorsAndCheckForOOM();
    }
    return true;
}

void GrGLGpu::willExecute() {
    if (fStagingBufferManager) { fStagingBufferManager->detachBuffers(); }
}

void GrGLGpu::submit(GrOpsRenderPass* renderPass) {
    SkASSERT(fCachedOpsRenderPass.get() == renderPass);
    fCachedOpsRenderPass->reset();
}

GrGLsync GrGLGpu::insertSync() { return static_cast<GrGLsync>(skia_rs_gl_insert_sync(fRustGl)); }
bool GrGLGpu::testSync(GrGLsync s) { return skia_rs_gl_test_sync(fRustGl, static_cast<void*>(s)); }
void GrGLGpu::deleteSync(GrGLsync s) { skia_rs_gl_delete_sync(fRustGl, static_cast<void*>(s)); }

std::unique_ptr<GrSemaphore> GrGLGpu::makeSemaphore(bool isOwned) {
    return GrGLSemaphore::Make(this, isOwned);
}
std::unique_ptr<GrSemaphore> GrGLGpu::wrapBackendSemaphore(const GrBackendSemaphore&,
                                                           GrSemaphoreWrapType, GrWrapOwnership) {
    SK_ABORT("Unsupported");
}
void GrGLGpu::insertSemaphore(GrSemaphore* sem) {
    static_cast<GrGLSemaphore*>(sem)->setSync(
            static_cast<GrGLsync>(skia_rs_gl_insert_semaphore(fRustGl)));
}
void GrGLGpu::waitSemaphore(GrSemaphore* sem) {
    skia_rs_gl_wait_semaphore(fRustGl, static_cast<void*>(static_cast<GrGLSemaphore*>(sem)->sync()));
}

std::optional<GrTimerQuery> GrGLGpu::startTimerQuery() {
    GrGLuint q = skia_rs_gl_start_timer_query(fRustGl);
    return q ? std::optional<GrTimerQuery>(GrTimerQuery{q}) : std::nullopt;
}
void GrGLGpu::endTimerQuery(const GrTimerQuery&) { skia_rs_gl_end_timer_query(fRustGl); }
uint64_t GrGLGpu::getTimerQueryResult(GrGLuint q) {
    return skia_rs_gl_get_timer_query_result(fRustGl, q);
}

void GrGLGpu::checkFinishedCallbacks() { fFinishCallbacks.check(); }
void GrGLGpu::finishOutstandingGpuWork() { skia_rs_gl_finish(fRustGl); }
void GrGLGpu::clearErrorsAndCheckForOOM() { skia_rs_gl_clear_errors_and_check_oom(fRustGl); }
GrGLenum GrGLGpu::getErrorAndCheckForOOM() { return skia_rs_gl_get_error_and_check_oom(fRustGl); }

std::unique_ptr<GrSemaphore> GrGLGpu::prepareTextureForCrossContextUsage(GrTexture*) {
    auto sem = this->makeSemaphore(true);
    this->insertSemaphore(sem.get());
    this->flush(FlushType::kForce);
    return sem;
}

int GrGLGpu::TextureToCopyProgramIdx(GrTexture* texture) {
    int32_t idx = skia_rs_ganesh_gl_gpu_texture_to_copy_program_idx(
            static_cast<uint32_t>(texture->textureType()));
    if (idx < 0) {
        SK_ABORT("Unexpected samper type");
    }
    return idx;
}

#ifdef SK_ENABLE_DUMP_GPU
void GrGLGpu::onDumpJSON(SkJSONWriter* writer) const {
    writer->beginObject("GL GPU");
    const GrGLubyte* str;
    GR_GL_CALL_RET(this->glInterface(), str, GetString(GR_GL_VERSION));
    writer->appendCString("GL_VERSION", reinterpret_cast<const char*>(str));
    GR_GL_CALL_RET(this->glInterface(), str, GetString(GR_GL_RENDERER));
    writer->appendCString("GL_RENDERER", reinterpret_cast<const char*>(str));
    GR_GL_CALL_RET(this->glInterface(), str, GetString(GR_GL_VENDOR));
    writer->appendCString("GL_VENDOR", reinterpret_cast<const char*>(str));
    GR_GL_CALL_RET(this->glInterface(), str, GetString(GR_GL_SHADING_LANGUAGE_VERSION));
    writer->appendCString("GL_SHADING_LANGUAGE_VERSION", reinterpret_cast<const char*>(str));
    writer->appendName("extensions");
    glInterface()->fExtensions.dumpJSON(writer);
    writer->endObject();
}
#endif
