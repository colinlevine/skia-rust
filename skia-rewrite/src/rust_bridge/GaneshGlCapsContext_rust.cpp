/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-ganesh-gl-core`:
//   - src/gpu/ganesh/gl/GrGLContext.cpp
//   - src/gpu/ganesh/gl/GrGLCaps.cpp

#include "include/core/SkColor.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDriverBugWorkarounds.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/gl/GrGLBackendSurface.h"
#include "include/gpu/ganesh/gl/GrGLFunctions.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/GrGLTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMath.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/gpu/Blend.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/TestFormatColorTypeCombination.h"
#include "src/gpu/ganesh/gl/GrGLCaps.h"
#include "src/gpu/ganesh/gl/GrGLContext.h"
#include "src/gpu/ganesh/gl/GrGLDefines.h"
#include "src/gpu/ganesh/gl/GrGLGLSL.h"
#include "src/gpu/ganesh/gl/GrGLRenderTarget.h"
#include "src/gpu/ganesh/gl/GrGLTexture.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_gl_core.h"
#include "src/sksl/SkSLGLSL.h"

#ifdef SK_ENABLE_DUMP_GPU
#include "src/utils/SkJSONWriter.h"
#endif
#ifdef SK_BUILD_FOR_ANDROID
#include <sys/system_properties.h>
#endif
#if defined(SK_BUILD_FOR_IOS)
#include <TargetConditionals.h>
#endif

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <utility>
#include <vector>

namespace {

static_assert(kGrGLColorFormatCount == 25);
static_assert(kGrColorTypeCnt == 37);

const uint8_t* gl_get_string(const void* iface, uint32_t name) {
    const GrGLubyte* r;
    GR_GL_CALL_RET(static_cast<const GrGLInterface*>(iface), r, GetString(name));
    return r;
}
void gl_get_integerv(const void* iface, uint32_t pname, int32_t* params) {
    GR_GL_CALL(static_cast<const GrGLInterface*>(iface), GetIntegerv(pname, params));
}
void gl_get_floatv(const void* iface, uint32_t pname, float* params) {
    GR_GL_CALL(static_cast<const GrGLInterface*>(iface), GetFloatv(pname, params));
}
void gl_get_shader_precision(const void* iface, uint32_t st, uint32_t pt, int32_t* r, int32_t* p) {
    GR_GL_CALL(static_cast<const GrGLInterface*>(iface), GetShaderPrecisionFormat(st, pt, r, p));
}
void gl_get_internalformativ(const void* iface, uint32_t t, uint32_t f, uint32_t p, int32_t s,
                             int32_t* out) {
    GR_GL_CALL(static_cast<const GrGLInterface*>(iface), GetInternalformativ(t, f, p, s, out));
}

constexpr SkiaRsGlCoreProcs kCapsCoreProcs{
        gl_get_string, gl_get_integerv, gl_get_floatv, gl_get_shader_precision,
        gl_get_internalformativ};

#ifndef SKIA_RS_U_SkiaRsGlDriverInfo_anonymous_to_ffi_driver_info__b2039a
#define SKIA_RS_U_SkiaRsGlDriverInfo_anonymous_to_ffi_driver_info__b2039a
SkiaRsGlDriverInfo to_ffi_driver_info(const GrGLDriverInfo& i) {
    return {static_cast<uint32_t>(i.fStandard), i.fVersion, i.fGLSLVersion,
            static_cast<uint32_t>(i.fVendor), static_cast<uint32_t>(i.fRenderer),
            static_cast<uint32_t>(i.fDriver), i.fDriverVersion,
            static_cast<uint32_t>(i.fANGLEBackend), static_cast<uint32_t>(i.fANGLEVendor),
            static_cast<uint32_t>(i.fANGLERenderer), static_cast<uint32_t>(i.fANGLEDriver),
            i.fANGLEDriverVersion, static_cast<uint32_t>(i.fWebGLVendor),
            static_cast<uint32_t>(i.fWebGLRenderer), i.fIsOverCommandBuffer,
            i.fIsRunningOverVirgl};
}
#endif

bool ctx_info_has_ext_cb(const void* ctx, const char* ext) {
    return static_cast<const GrGLContextInfo*>(ctx)->hasExtension(ext);
}

skgpu::Swizzle swizzle_from_key(uint16_t key) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto ch = [&](int shift) { unsigned idx = (key >> shift) & 0xfU; return idx < 6 ? kChars[idx] : 'r'; };
    return skgpu::Swizzle(ch(0), ch(4), ch(8), ch(12));
}

bool has_msaa_render_buffer(const GrSurfaceProxy* surf, const GrGLCaps& glCaps) {
    const GrRenderTargetProxy* rt = surf->asRenderTargetProxy();
    return rt && rt->numSamples() > 1 && glCaps.usesMSAARenderBuffers() && !rt->glRTFBOIDIs0();
}

GrGLStandard effective_standard(GrGLStandard std_in) {
#if SK_ASSUME_GL_ES
    sk_ignore_unused_variable(std_in);
    return kGLES_GrGLStandard;
#elif SK_ASSUME_GL
    sk_ignore_unused_variable(std_in);
    return kGL_GrGLStandard;
#elif SK_ASSUME_WEBGL
    sk_ignore_unused_variable(std_in);
    return kWebGL_GrGLStandard;
#else
    return std_in;
#endif
}

}  // namespace

// ============================================================================
// GrGLContext.cpp
// ============================================================================

std::unique_ptr<GrGLContext> GrGLContext::Make(sk_sp<const GrGLInterface> interface,
                                               const GrContextOptions& options) {
    if (!interface->validate()) { return nullptr; }
    ConstructorArgs args;
    args.fDriverInfo = GrGLGetDriverInfo(interface.get());
    if (args.fDriverInfo.fVersion == GR_GL_INVALID_VER) { return nullptr; }

    SkiaRsGlContextGlslAdjustInput inp{};
    inp.driver_info = to_ffi_driver_info(args.fDriverInfo);
    inp.standard = static_cast<uint32_t>(effective_standard(interface->fStandard));
    inp.disable_driver_correctness_workarounds = options.fDisableDriverCorrectnessWorkarounds;
    inp.prefer_external_images_over_es3 = options.fPreferExternalImagesOverES3;
#ifdef SK_BUILD_FOR_ANDROID
    inp.is_android = true;
    char androidAPIVersion[PROP_VALUE_MAX];
    int strLength = __system_property_get("ro.build.version.sdk", androidAPIVersion);
    inp.android_api_version = (strLength == 0) ? -1 : atoi(androidAPIVersion);
#else
    inp.is_android = false;
    inp.android_api_version = -1;
#endif
    inp.has_ext_oes_egl_image_external = interface->hasExtension("GL_OES_EGL_image_external");
    inp.has_ext_oes_egl_image_external_essl3 =
            interface->hasExtension("GL_OES_EGL_image_external_essl3") ||
            interface->hasExtension("OES_EGL_image_external_essl3");

    uint32_t outGen = 0;
    if (!skia_rs_ganesh_gl_core_context_resolve_glsl_generation(&inp, &outGen)) { return nullptr; }
    args.fGLSLGeneration = static_cast<SkSL::GLSLGeneration>(outGen);
    args.fContextOptions = &options;
    args.fInterface = std::move(interface);
    return std::unique_ptr<GrGLContext>(new GrGLContext(std::move(args)));
}

GrGLContext::~GrGLContext() {}

GrGLContextInfo::GrGLContextInfo(ConstructorArgs&& args)
        : fInterface(std::move(args.fInterface))
        , fDriverInfo(args.fDriverInfo)
        , fGLSLGeneration(args.fGLSLGeneration)
        , fGLCaps(sk_make_sp<GrGLCaps>(*args.fContextOptions, *this, fInterface.get())) {}

// ============================================================================
// GrGLCaps.cpp — Non-static free helper functions (preserving exact linkage)
// ============================================================================

const char* get_glsl_version_decl_string(GrGLStandard standard,
                                         SkSL::GLSLGeneration generation,
                                         bool isCoreProfile) {
    return skia_rs_ganesh_gl_core_caps_glsl_version_decl_string(
            static_cast<uint32_t>(effective_standard(standard)),
            static_cast<uint32_t>(generation), isCoreProfile);
}

bool is_float_fp32(const GrGLContextInfo& ctxInfo, const GrGLInterface* gli, GrGLenum precision) {
    return skia_rs_ganesh_gl_core_caps_is_float_fp32(
            &kCapsCoreProcs, gli,
            static_cast<uint32_t>(effective_standard(ctxInfo.standard())),
            ctxInfo.version(), ctxInfo.hasExtension("GL_ARB_ES2_compatibility"), precision);
}

size_t offset_alignment_for_transfer_buffer(GrGLenum externalType) {
    return skia_rs_ganesh_gl_core_caps_offset_alignment_for_transfer_buffer(externalType);
}

// ============================================================================
// GrGLCaps.cpp — Class implementation
// ============================================================================

GrGLCaps::GrGLCaps(const GrContextOptions& contextOptions,
                   const GrGLContextInfo& ctxInfo,
                   const GrGLInterface* glInterface)
        : INHERITED(contextOptions) {
    fStandard = ctxInfo.standard();
    fShaderCaps = std::make_unique<GrShaderCaps>();
    this->init(contextOptions, ctxInfo, glInterface);
}

void GrGLCaps::init(const GrContextOptions& contextOptions,
                    const GrGLContextInfo& ctxInfo,
                    const GrGLInterface* gli) {
    GrGLStandard standard = effective_standard(ctxInfo.standard());

#if defined(GPU_TEST_UTILS)
    const GrGLubyte* deviceName;
    GR_GL_CALL_RET(gli, deviceName, GetString(GR_GL_RENDERER));
    this->setDeviceName(reinterpret_cast<const char*>(deviceName));
#endif

    SkiaRsGlCapsInitOptions opts{};
    opts.driver_info = {static_cast<uint32_t>(standard), ctxInfo.version(), 0,
                        static_cast<uint32_t>(ctxInfo.vendor()),
                        static_cast<uint32_t>(ctxInfo.renderer()),
                        static_cast<uint32_t>(ctxInfo.driver()), ctxInfo.driverVersion(),
                        static_cast<uint32_t>(ctxInfo.angleBackend()),
                        static_cast<uint32_t>(ctxInfo.angleVendor()),
                        static_cast<uint32_t>(ctxInfo.angleRenderer()),
                        static_cast<uint32_t>(ctxInfo.angleDriver()), ctxInfo.angleDriverVersion(),
                        static_cast<uint32_t>(ctxInfo.webglVendor()),
                        static_cast<uint32_t>(ctxInfo.webglRenderer()),
                        ctxInfo.isOverCommandBuffer(), ctxInfo.isRunningOverVirgl()};
    opts.glsl_generation = static_cast<uint32_t>(ctxInfo.glslGeneration());
    opts.has_start_and_end_tiling_funcs =
            static_cast<bool>(gli->fFunctions.fStartTiling) &&
            static_cast<bool>(gli->fFunctions.fEndTiling);
    opts.initial_buffer_map_threshold = fBufferMapThreshold;
    opts.avoid_stencil_buffers = contextOptions.fAvoidStencilBuffers;
    opts.disable_driver_correctness_workarounds = contextOptions.fDisableDriverCorrectnessWorkarounds;
    opts.do_manual_mipmapping_option = contextOptions.fDoManualMipmapping;
    opts.always_use_tex_storage_when_available = contextOptions.fAlwaysUseTexStorageWhenAvailable;
    opts.allow_msaa_on_new_intel = contextOptions.fAllowMSAAOnNewIntel;
    opts.wb_pack_parameters_workaround_with_pack_buffer =
            fDriverBugWorkarounds.pack_parameters_workaround_with_pack_buffer;
    opts.wb_disable_discard_framebuffer = fDriverBugWorkarounds.disable_discard_framebuffer;
    opts.wb_gl_clear_broken = fDriverBugWorkarounds.gl_clear_broken;
    opts.wb_disallow_large_instanced_draw = fDriverBugWorkarounds.disallow_large_instanced_draw;
    opts.wb_disable_blend_equation_advanced = fDriverBugWorkarounds.disable_blend_equation_advanced;
#ifdef SK_BUILD_FOR_ANDROID
    opts.is_android = true;
#if __ANDROID_API__ >= 26
    opts.android_api_at_least_26 = true;
#endif
#endif
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    opts.is_android_framework = true;
#endif
#ifdef SK_BUILD_FOR_MAC
    opts.is_mac = true;
#if defined(__has_feature) && __has_feature(thread_sanitizer)
    opts.is_mac_tsan = true;
#endif
#endif
#ifdef SK_BUILD_FOR_IOS
    opts.is_ios = true;
#if TARGET_OS_SIMULATOR
    opts.is_ios_simulator = true;
#endif
#endif
#ifdef SK_BUILD_FOR_WIN
    opts.is_win = true;
#endif

    struct EmitCtx {
        skia_private::TArray<GrGLenum, true>* progBinFormats;
        FormatInfo* formatTable;
    } emitCtx{&fProgramBinaryFormats, fFormatTable.data()};
    auto emitCb = [](void* ctx, uint32_t tag, const int32_t* data, size_t len) {
        auto* e = static_cast<EmitCtx*>(ctx);
        if (tag == 0xFFFF) {
            e->progBinFormats->resize_back(static_cast<int>(len));
            if (len > 0) { memcpy(e->progBinFormats->data(), data, len * sizeof(int32_t)); }
        } else if (tag < kGrGLColorFormatCount) {
            auto& dst = e->formatTable[tag].fColorSampleCounts;
            dst.clear();
            if (len > 0) {
                dst.resize(static_cast<int>(len));
                memcpy(dst.begin(), data, len * sizeof(int32_t));
            }
        }
    };

    auto resolved = std::make_unique<SkiaRsGlCapsResolved>();
    skia_rs_ganesh_gl_core_caps_init_and_resolve(
            &opts, &kCapsCoreProcs, gli, ctx_info_has_ext_cb, &ctxInfo, emitCb, &emitCtx,
            resolved.get());
    const auto& r = *resolved;

    fMaxFragmentUniformVectors = r.max_fragment_uniform_vectors;
    fMaxTextureMaxAnisotropy = r.max_texture_max_anisotropy;
    fMSFBOType = static_cast<MSFBOType>(r.ms_fbo_type);
    fInvalidateFBType = static_cast<InvalidateFBType>(r.invalidate_fb_type);
    fInvalidateBufferType = static_cast<InvalidateBufferType>(r.invalidate_buffer_type);
    fMapBufferType = static_cast<MapBufferType>(r.map_buffer_type);
    fTransferBufferType = static_cast<TransferBufferType>(r.transfer_buffer_type);
    fFenceType = static_cast<FenceType>(r.fence_type);
    fTimerQueryType = static_cast<TimerQueryType>(r.timer_query_type);
    fMultiDrawType = static_cast<MultiDrawType>(r.multi_draw_type);
    fRegenerateMipmapType = static_cast<RegenerateMipmapType>(r.regenerate_mipmap_type);
    fBlitFramebufferFlags = r.blit_framebuffer_flags;
    fMaxInstancesPerDrawWithoutCrashing = r.max_instances_per_draw_without_crashing;

    fPackFlipYSupport = r.pack_flip_y_support; fTextureUsageSupport = r.texture_usage_support;
    fImagingSupport = r.imaging_support; fVertexArrayObjectSupport = r.vertex_array_object_support;
    fDebugSupport = r.debug_support; fES2CompatibilitySupport = r.es2_compatibility_support;
    fStrictProtectedness = r.strict_protectedness; fDrawRangeElementsSupport = r.draw_range_elements_support;
    fBaseVertexBaseInstanceSupport = r.base_vertex_base_instance_support; fIsCoreProfile = r.is_core_profile;
    fBindFragDataLocationSupport = r.bind_frag_data_location_support; fBindUniformLocationSupport = r.bind_uniform_location_support;
    fRectangleTextureSupport = r.rectangle_texture_support; fMipmapLevelControlSupport = r.mipmap_level_control_support;
    fMipmapLodControlSupport = r.mipmap_lod_control_support; fClearTextureSupport = r.clear_texture_support;
    fProgramBinarySupport = r.program_binary_support; fProgramParameterSupport = r.program_parameter_support;
    fSamplerObjectSupport = r.sampler_object_support; fUseSamplerObjects = r.use_sampler_objects;
    fTextureSwizzleSupport = r.texture_swizzle_support; fTiledRenderingSupport = r.tiled_rendering_support;
    fFenceSyncSupport = r.fence_sync_support; fFBFetchRequiresEnablePerSample = r.fb_fetch_requires_enable_per_sample;
    fSRGBWriteControl = r.srgb_write_control; fSkipErrorChecks = r.skip_error_checks;
    fClientCanDisableMultisample = r.client_can_disable_multisample; fDoManualMipmapping = r.do_manual_mipmapping;
    fClearToBoundaryValuesIsBroken = r.clear_to_boundary_values_is_broken; fDrawArraysBaseVertexIsBroken = r.draw_arrays_base_vertex_is_broken;
    fDisallowTexSubImageForUnormConfigTexturesEverBoundToFBO = r.disallow_tex_sub_image_for_unorm_config_textures_ever_bound_to_fbo;
    fUseDrawInsteadOfAllRenderTargetWrites = r.use_draw_instead_of_all_render_target_writes;
    fRequiresCullFaceEnableDisableWhenDrawingLinesAfterNonLines = r.requires_cull_face_enable_disable_when_drawing_lines_after_non_lines;
    fDontSetBaseOrMaxLevelForExternalTextures = r.dont_set_base_or_max_level_for_external_textures;
    fNeverDisableColorWrites = r.never_disable_color_writes;
    fMustSetAnyTexParameterToEnableMipmapping = r.must_set_any_tex_parameter_to_enable_mipmapping;
    fAllowBGRA8CopyTexSubImage = r.allow_bgra8_copy_tex_sub_image; fAllowSRGBCopyTexSubImage = r.allow_srgb_copy_tex_sub_image;
    fDisallowDynamicMSAA = r.disallow_dynamic_msaa;
    fMustResetBlendFuncBetweenDualSourceAndDisable = r.must_reset_blend_func_between_dual_source_and_disable;
    fBindTexture0WhenChangingTextureFBOMultisampleCount = r.bind_texture0_when_changing_texture_fbo_multisample_count;
    fRebindColorAttachmentAfterCheckFramebufferStatus = r.rebind_color_attachment_after_check_framebuffer_status;
    fBindDefaultFramebufferOnPresent = r.bind_default_framebuffer_on_present; fFlushBeforeWritePixels = r.flush_before_write_pixels;
    fDisableScalingCopyAsDraws = r.disable_scaling_copy_as_draws; fPadRG88TransferAlignment = r.pad_rg88_transfer_alignment;

    fMaxVertexAttributes = r.max_vertex_attributes; fMaxTextureSize = r.max_texture_size;
    fMaxRenderTargetSize = r.max_render_target_size; fMaxPreferredRenderTargetSize = r.max_preferred_render_target_size;
    fMaxWindowRectangles = r.max_window_rectangles; fBufferMapThreshold = r.buffer_map_threshold;
    fBlendEquationSupport = static_cast<BlendEquationSupport>(r.blend_equation_support);
    fAdvBlendEqDisableFlags |= r.adv_blend_eq_disable_flags; fMapBufferFlags = r.map_buffer_flags;
    if (r.supported_gpu_stats != 0) { fSupportedGpuStats |= static_cast<skgpu::GpuStatsFlags>(r.supported_gpu_stats); }
    fWritePixelsRowBytesSupport = r.write_pixels_row_bytes_support; fReadPixelsRowBytesSupport = r.read_pixels_row_bytes_support;
    fTransferPixelsToRowBytesSupport = r.transfer_pixels_to_row_bytes_support; fTextureBarrierSupport = r.texture_barrier_support;
    fSampleLocationsSupport = r.sample_locations_support; fUsePrimitiveRestart = r.use_primitive_restart;
    fPreferFullscreenClears = r.prefer_fullscreen_clears; fDiscardStencilValuesAfterRenderPass = r.discard_stencil_values_after_render_pass;
    fClearsAreFasterThanLoads = r.clears_are_faster_than_loads; fDrawInstancedSupport = r.draw_instanced_support;
    fClampToBorderSupport = r.clamp_to_border_support;
    if (r.supports_ahardware_buffer_images) { fSupportsAHardwareBufferImages = true; }
    fMustSyncGpuDuringAbandon = r.must_sync_gpu_during_abandon; fSupportsProtectedContent = r.supports_protected_content;
    fConservativeRasterSupport = r.conservative_raster_support; fWireframeSupport = r.wireframe_support;
    fPreferClientSideDynamicBuffers = r.prefer_client_side_dynamic_buffers; fMSAAResolvesAutomatically = r.msaa_resolves_automatically;
    fTransferFromBufferToTextureSupport = r.transfer_from_buffer_to_texture_support;
    fTransferFromSurfaceToBufferSupport = r.transfer_from_surface_to_buffer_support;
    fTransferFromBufferToBufferSupport = r.transfer_from_buffer_to_buffer_support;
    fNPOTTextureTileSupport = r.npot_texture_tile_support; fMipmapSupport = r.mipmap_support;
    fAnisoSupport = r.aniso_support; fGpuTracingSupport = r.gpu_tracing_support;
    fReuseScratchTextures = r.reuse_scratch_textures;
    if (r.set_prefer_vram_use_over_flushes) { fPreferVRAMUseOverFlushes = r.prefer_vram_use_over_flushes; }
    fMustClearUploadedBufferData = r.must_clear_uploaded_buffer_data; fShouldInitializeTextures = r.should_initialize_textures;
    fOversizedStencilSupport = r.oversized_stencil_support; fNativeDrawIndirectSupport = r.native_draw_indirect_support;
    fUseClientSideIndirectBuffers = r.use_client_side_indirect_buffers; fBackendSemaphoreSupport = r.backend_semaphore_support;
    fSemaphoreSupport = r.semaphore_support; fFinishedProcAsyncCallbackSupport = r.finished_proc_async_callback_support;
    fCrossContextTextureSupport = r.cross_context_texture_support; fHalfFloatVertexAttributeSupport = r.half_float_vertex_attribute_support;
    fDynamicStateArrayGeometryProcessorTextureSupport = r.dynamic_state_array_geometry_processor_texture_support;
    fShouldCollapseSrcOverToSrcWhenAble = r.should_collapse_src_over_to_src_when_able;
    fAvoidLargeIndexBufferDraws = r.avoid_large_index_buffer_draws;
    if (r.avoid_dithering) { fAvoidDithering = true; }
    fEnforceImageFootprintFitsIn32Bits = r.enforce_image_footprint_fits_in_32_bits;
    fPerformColorClearsAsDraws = r.perform_color_clears_as_draws; fPerformStencilClearsAsDraws = r.perform_stencil_clears_as_draws;
    fDisablePerspectiveSDFText = r.disable_perspective_sdf_text; fDisableTessellationPathRenderer = r.disable_tessellation_path_renderer;
    fNativeDrawIndexedIndirectIsBroken = r.native_draw_indexed_indirect_is_broken; fAvoidLineDraws = r.avoid_line_draws;
    fAvoidReorderingRenderTasks = r.avoid_reordering_render_tasks;
    if (r.set_wb_flush_queries_before_deleting_or_unbinding_fbo) { fDriverBugWorkarounds.flush_queries_before_deleting_or_unbinding_fbo = true; }
    if (r.set_wb_ensure_previous_framebuffer_not_deleted) { fDriverBugWorkarounds.ensure_previous_framebuffer_not_deleted = true; }

    GrShaderCaps* sc = fShaderCaps.get();
    sc->fGLSLGeneration = static_cast<SkSL::GLSLGeneration>(r.sc_glsl_generation);
    sc->fVersionDeclString = get_glsl_version_decl_string(standard, sc->fGLSLGeneration, fIsCoreProfile);
    sc->fAdvBlendEqInteraction = static_cast<GrShaderCaps::AdvBlendEqInteraction>(r.sc_adv_blend_eq_interaction);
    sc->fMaxFragmentSamplers = r.sc_max_fragment_samplers;
    sc->fFBFetchColorName = skia_rs_ganesh_gl_core_caps_static_str(r.sc_fb_fetch_color_name_id);
    sc->fFBFetchExtensionString = skia_rs_ganesh_gl_core_caps_static_str(r.sc_fb_fetch_extension_str_id);
    sc->fNoPerspectiveInterpolationExtensionString = skia_rs_ganesh_gl_core_caps_static_str(r.sc_noperspective_extension_str_id);
    sc->fSampleVariablesExtensionString = skia_rs_ganesh_gl_core_caps_static_str(r.sc_sample_variables_extension_str_id);
    sc->fShaderDerivativeExtensionString = skia_rs_ganesh_gl_core_caps_static_str(r.sc_shader_derivative_extension_str_id);
    sc->fSecondaryOutputExtensionString = skia_rs_ganesh_gl_core_caps_static_str(r.sc_secondary_output_extension_str_id);
    sc->fExternalTextureExtensionString = skia_rs_ganesh_gl_core_caps_static_str(r.sc_external_texture_extension_str_id);
    sc->fSecondExternalTextureExtensionString = skia_rs_ganesh_gl_core_caps_static_str(r.sc_second_external_texture_extension_str_id);
    sc->fFBFetchNeedsCustomOutput = r.sc_fb_fetch_needs_custom_output; sc->fFBFetchSupport = r.sc_fb_fetch_support;
    sc->fUsesPrecisionModifiers = r.sc_uses_precision_modifiers; sc->fFlatInterpolationSupport = r.sc_flat_interpolation_support;
    sc->fPreferFlatInterpolation = r.sc_prefer_flat_interpolation; sc->fNoPerspectiveInterpolationSupport = r.sc_noperspective_interpolation_support;
    sc->fSampleMaskSupport = r.sc_sample_mask_support; sc->fExternalTextureSupport = r.sc_external_texture_support;
    sc->fVertexIDSupport = r.sc_vertex_id_support; sc->fInfinitySupport = r.sc_infinity_support;
    sc->fNonconstantArrayIndexSupport = r.sc_nonconstant_array_index_support; sc->fBitManipulationSupport = r.sc_bit_manipulation_support;
    sc->fFloatIs32Bits = r.sc_float_is_32_bits; sc->fHalfIs32Bits = r.sc_half_is_32_bits;
    sc->fHasLowFragmentPrecision = r.sc_has_low_fragment_precision; sc->fBuiltinFMASupport = r.sc_builtin_fma_support;
    sc->fBuiltinDeterminantSupport = r.sc_builtin_determinant_support; sc->fDualSourceBlendingSupport = r.sc_dual_source_blending_support;
    sc->fShaderDerivativeSupport = r.sc_shader_derivative_support; sc->fExplicitTextureLodSupport = r.sc_explicit_texture_lod_support;
    sc->fIntegerSupport = r.sc_integer_support; sc->fNonsquareMatrixSupport = r.sc_nonsquare_matrix_support;
    sc->fInverseHyperbolicSupport = r.sc_inverse_hyperbolic_support; sc->fRewriteSwitchStatements = r.sc_rewrite_switch_statements;
    sc->fCanUseVoidInSequenceExpressions = r.sc_can_use_void_in_sequence_expressions; sc->fCanUseMinAndAbsTogether = r.sc_can_use_min_and_abs_together;
    sc->fCanUseFractForNegativeValues = r.sc_can_use_fract_for_negative_values; sc->fMustForceNegatedAtanParamToFloat = r.sc_must_force_negated_atan_param_to_float;
    sc->fMustForceNegatedLdexpParamToMultiply = r.sc_must_force_negated_ldexp_param_to_multiply; sc->fMustDoOpBetweenFloorAndAbs = r.sc_must_do_op_between_floor_and_abs;
    sc->fRequiresLocalOutputColorForFBFetch = r.sc_requires_local_output_color_for_fb_fetch; sc->fMustObfuscateUniformColor = r.sc_must_obfuscate_uniform_color;
    sc->fPerlinNoiseRoundingFix = r.sc_perlin_noise_rounding_fix; sc->fAvoidDfDxForGradientsWhenPossible = r.sc_avoid_dfdx_for_gradients_when_possible;
    sc->fMustGuardDivisionEvenAfterExplicitZeroCheck = r.sc_must_guard_division_even_after_explicit_zero_check;
    sc->fRewriteMatrixComparisons = r.sc_rewrite_matrix_comparisons; sc->fCanUseFragCoord = r.sc_can_use_frag_coord;
    sc->fMustWriteToFragColor = r.sc_must_write_to_frag_color; sc->fRemoveConstFromFunctionParameters = r.sc_remove_const_from_function_parameters;
    sc->fNoDefaultPrecisionForExternalSamplers = r.sc_no_default_precision_for_external_samplers;

    fStencilFormats.clear();
    for (uint8_t i = 0; i < r.stencil_format_count; ++i) {
        fStencilFormats.push_back(static_cast<GrGLFormat>(r.stencil_formats[i]));
    }
    fColorTypeToFormatTable.fill(GrGLFormat::kUnknown);
    for (int i = 0; i < kGrColorTypeCnt; ++i) {
        auto fmt = static_cast<GrGLFormat>(r.color_type_to_format[i]);
        if (fmt != GrGLFormat::kUnknown) { this->setColorTypeFormat(static_cast<GrColorType>(i), fmt); }
    }
    for (int i = 0; i < kGrGLColorFormatCount; ++i) {
        const auto& src = r.format_table[i];
        FormatInfo& dst = fFormatTable[i];
        dst.fFlags = src.flags;
        dst.fFormatType = static_cast<FormatType>(src.format_type);
        dst.fCompressedInternalFormat = src.compressed_internal_format;
        dst.fInternalFormatForTexImageOrStorage = src.internal_format_for_tex_image_or_storage;
        dst.fInternalFormatForRenderbuffer = src.internal_format_for_renderbuffer;
        dst.fDefaultExternalFormat = src.default_external_format;
        dst.fDefaultExternalType = src.default_external_type;
        dst.fDefaultColorType = static_cast<GrColorType>(src.default_color_type);
        dst.fColorTypeInfoCount = src.color_type_info_count;
        if (src.color_type_info_count > 0) {
            dst.fColorTypeInfos = std::make_unique<ColorTypeInfo[]>(src.color_type_info_count);
            for (int j = 0; j < src.color_type_info_count; ++j) {
                const auto& sct = src.color_type_infos[j];
                auto& dct = dst.fColorTypeInfos[j];
                dct.fColorType = static_cast<GrColorType>(sct.color_type);
                dct.fFlags = sct.flags;
                dct.fReadSwizzle = swizzle_from_key(sct.read_swizzle_key);
                dct.fWriteSwizzle = swizzle_from_key(sct.write_swizzle_key);
                dct.fExternalIOFormatCount = sct.external_io_format_count;
                if (sct.external_io_format_count > 0) {
                    dct.fExternalIOFormats = std::make_unique<ColorTypeInfo::ExternalIOFormats[]>(
                            sct.external_io_format_count);
                    for (int k = 0; k < sct.external_io_format_count; ++k) {
                        const auto& sio = sct.external_io_formats[k];
                        auto& dio = dct.fExternalIOFormats[k];
                        dio.fColorType = static_cast<GrColorType>(sio.color_type);
                        dio.fExternalType = sio.external_type;
                        dio.fExternalTexImageFormat = sio.external_tex_image_format;
                        dio.fExternalReadFormat = sio.external_read_format;
                        dio.fRequiresImplementationReadQuery = sio.requires_implementation_read_query;
                    }
                }
            }
        }
    }

    this->finishInitialization(contextOptions);
    fAvoidStencilBuffers = r.avoid_stencil_buffers;
    sc->fDstReadInShaderSupport = sc->fFBFetchSupport;
    SkASSERT(fMSAAResolvesAutomatically ==
             (fMSFBOType == kES_EXT_MsToTexture_MSFBOType ||
              fMSFBOType == kES_IMG_MsToTexture_MSFBOType));
}

void GrGLCaps::initGLSL(const GrGLContextInfo&, const GrGLInterface*) {}
void GrGLCaps::initFSAASupport(const GrContextOptions&, const GrGLContextInfo&, const GrGLInterface*) {}
void GrGLCaps::initBlendEqationSupport(const GrGLContextInfo&) {}
void GrGLCaps::initStencilSupport(const GrGLContextInfo&) {}
void GrGLCaps::applyDriverCorrectnessWorkarounds(const GrGLContextInfo&, const GrContextOptions&,
                                                 const GrGLInterface*, GrShaderCaps*,
                                                 FormatWorkarounds*) {}
void GrGLCaps::initFormatTable(const GrGLContextInfo& ctxInfo, const GrGLInterface* gli,
                               const FormatWorkarounds&) {
    this->setupSampleCounts(ctxInfo, gli);
}

void GrGLCaps::setupSampleCounts(const GrGLContextInfo& ctxInfo, const GrGLInterface* gli) {
    uint32_t flags[kGrGLColorFormatCount];
    uint32_t rbFmts[kGrGLColorFormatCount];
    for (int i = 0; i < kGrGLColorFormatCount; ++i) {
        flags[i] = fFormatTable[i].fFlags;
        rbFmts[i] = this->getRenderbufferInternalFormat(static_cast<GrGLFormat>(i));
    }
#if defined(SK_BUILD_FOR_IOS) && TARGET_OS_SIMULATOR
    constexpr bool kIsIosSim = true;
#else
    constexpr bool kIsIosSim = false;
#endif
    auto emitCb = [](void* ctx, uint32_t idx, const int32_t* data, size_t len) {
        auto* tbl = static_cast<FormatInfo*>(ctx);
        if (idx < kGrGLColorFormatCount) {
            tbl[idx].fColorSampleCounts.clear();
            if (len > 0) {
                tbl[idx].fColorSampleCounts.resize(static_cast<int>(len));
                memcpy(tbl[idx].fColorSampleCounts.begin(), data, len * sizeof(int32_t));
            }
        }
    };
    skia_rs_ganesh_gl_core_caps_setup_sample_counts(
            &kCapsCoreProcs, gli,
            static_cast<uint32_t>(effective_standard(ctxInfo.standard())),
            ctxInfo.version(), static_cast<uint32_t>(fMSFBOType), kIsIosSim,
            flags, rbFmts, ctx_info_has_ext_cb, &ctxInfo, emitCb, fFormatTable.data());
}

#ifdef SK_ENABLE_DUMP_GPU
void GrGLCaps::onDumpJSON(SkJSONWriter* writer) const {
    writer->beginObject("GL caps");
    writer->beginArray("Stencil Formats");
    for (int i = 0; i < fStencilFormats.size(); ++i) {
        writer->beginObject(nullptr, false);
        writer->appendS32("stencil bits", GrGLFormatStencilBits(fStencilFormats[i]));
        writer->appendS32("total bytes", GrGLFormatBytesPerBlock(fStencilFormats[i]));
        writer->endObject();
    }
    writer->endArray();
    writer->appendBool("Core Profile", fIsCoreProfile);
    writer->appendCString("MSAA Type", skia_rs_ganesh_gl_core_caps_enum_name(1, static_cast<uint32_t>(fMSFBOType)));
    writer->appendCString("Invalidate FB Type", skia_rs_ganesh_gl_core_caps_enum_name(2, static_cast<uint32_t>(fInvalidateFBType)));
    writer->appendCString("Invalidate Buffer Type", skia_rs_ganesh_gl_core_caps_enum_name(3, static_cast<uint32_t>(fInvalidateBufferType)));
    writer->appendCString("Map Buffer Type", skia_rs_ganesh_gl_core_caps_enum_name(4, static_cast<uint32_t>(fMapBufferType)));
    writer->appendCString("Multi Draw Type", skia_rs_ganesh_gl_core_caps_enum_name(0, static_cast<uint32_t>(fMultiDrawType)));
    writer->appendS32("Max FS Uniform Vectors", fMaxFragmentUniformVectors);
    writer->appendBool("Pack Flip Y support", fPackFlipYSupport);
    writer->appendBool("Texture Usage support", fTextureUsageSupport);
    writer->appendBool("GL_ARB_imaging support", fImagingSupport);
    writer->appendBool("Vertex array object support", fVertexArrayObjectSupport);
    writer->appendBool("Debug support", fDebugSupport);
    writer->appendBool("ES2 compatibility support", fES2CompatibilitySupport);
    writer->appendBool("Strict Protectedness", fStrictProtectedness);
    writer->appendBool("drawRangeElements support", fDrawRangeElementsSupport);
    writer->appendBool("Base (vertex base) instance support", fBaseVertexBaseInstanceSupport);
    writer->appendBool("Bind uniform location support", fBindUniformLocationSupport);
    writer->appendBool("Rectangle texture support", fRectangleTextureSupport);
    writer->appendBool("Mipmap LOD control support", fMipmapLodControlSupport);
    writer->appendBool("Mipmap level control support", fMipmapLevelControlSupport);
    writer->appendBool("Clear texture support", fClearTextureSupport);
    writer->appendBool("Program binary support", fProgramBinarySupport);
    writer->appendBool("Program parameters support", fProgramParameterSupport);
    writer->appendBool("Sampler object support", fSamplerObjectSupport);
    writer->appendBool("Using sampler objects", fUseSamplerObjects);
    writer->appendBool("Texture swizzle support", fTextureSwizzleSupport);
    writer->appendBool("Tiled rendering support", fTiledRenderingSupport);
    writer->appendBool("Fence sync support", fFenceSyncSupport);
    writer->appendBool("FB fetch requires enable per sample", fFBFetchRequiresEnablePerSample);
    writer->appendBool("sRGB Write Control", fSRGBWriteControl);
    writer->appendBool("Intermediate texture for partial updates of unorm textures ever bound to FBOs",
                       fDisallowTexSubImageForUnormConfigTexturesEverBoundToFBO);
    writer->appendBool("Intermediate texture for all updates of textures bound to FBOs",
                       fUseDrawInsteadOfAllRenderTargetWrites);
    writer->appendBool("Max instances per draw without crashing (or zero)", fMaxInstancesPerDrawWithoutCrashing);
    writer->beginArray("formats");
    for (int i = 0; i < kGrGLColorFormatCount; ++i) {
        const auto& fi = fFormatTable[i];
        writer->beginObject(nullptr, false);
        writer->appendHexU32("flags", fi.fFlags);
        writer->appendHexU32("f_type", (uint32_t)fi.fFormatType);
        writer->appendHexU32("c_internal", fi.fCompressedInternalFormat);
        writer->appendHexU32("i_for_teximage", fi.fInternalFormatForTexImageOrStorage);
        writer->appendHexU32("i_for_renderbuffer", fi.fInternalFormatForRenderbuffer);
        writer->appendHexU32("default_ex_format", fi.fDefaultExternalFormat);
        writer->appendHexU32("default_ex_type", fi.fDefaultExternalType);
        writer->appendHexU32("default_color_type", (uint32_t)fi.fDefaultColorType);
        writer->beginArray("surface color types");
        for (int j = 0; j < fi.fColorTypeInfoCount; ++j) {
            const auto& ct = fi.fColorTypeInfos[j];
            writer->beginObject(nullptr, false);
            writer->appendHexU32("colorType", (uint32_t)ct.fColorType);
            writer->appendHexU32("flags", ct.fFlags);
            writer->beginArray("data color types");
            for (int k = 0; k < ct.fExternalIOFormatCount; ++k) {
                const auto& io = ct.fExternalIOFormats[k];
                writer->beginObject(nullptr, false);
                writer->appendHexU32("colorType", (uint32_t)io.fColorType);
                writer->appendHexU32("ex_type", io.fExternalType);
                writer->appendHexU32("ex_teximage", io.fExternalTexImageFormat);
                writer->appendHexU32("ex_read", io.fExternalReadFormat);
                writer->endObject();
            }
            writer->endArray();
            writer->endObject();
        }
        writer->endArray();
        writer->endObject();
    }
    writer->endArray();
    writer->endObject();
}
#else
void GrGLCaps::onDumpJSON(SkJSONWriter*) const {}
#endif

void GrGLCaps::getTexImageExternalFormatAndType(GrGLFormat fmt, GrGLenum* ef, GrGLenum* et) const {
    const auto& info = this->getFormatInfo(fmt);
    *et = info.fDefaultExternalType;
    *ef = info.fDefaultExternalFormat;
}

void GrGLCaps::getTexSubImageDefaultFormatTypeAndColorType(
        GrGLFormat fmt, GrGLenum* ef, GrGLenum* et, GrColorType* ct) const {
    const auto& info = this->getFormatInfo(fmt);
    *et = info.fDefaultExternalType;
    *ef = info.fDefaultExternalFormat;
    *ct = info.fDefaultColorType;
}

void GrGLCaps::getTexSubImageExternalFormatAndType(
        GrGLFormat sf, GrColorType sct, GrColorType mct, GrGLenum* ef, GrGLenum* et) const {
    this->getExternalFormat(sf, sct, mct, kTexImage_ExternalFormatUsage, ef, et);
}

void GrGLCaps::getReadPixelsFormat(
        GrGLFormat sf, GrColorType sct, GrColorType mct, GrGLenum* ef, GrGLenum* et) const {
    this->getExternalFormat(sf, sct, mct, kReadPixels_ExternalFormatUsage, ef, et);
}

void GrGLCaps::getExternalFormat(GrGLFormat sf, GrColorType sct, GrColorType mct,
                                 ExternalFormatUsage usage, GrGLenum* ef, GrGLenum* et) const {
    SkASSERT(ef && et);
    const auto& info = this->getFormatInfo(sf);
    *ef = info.externalFormat(sct, mct, usage);
    *et = info.externalType(sct, mct);
}

void GrGLCaps::setStencilFormatIndexForFormat(GrGLFormat format, int index) {
    SkASSERT(!this->hasStencilFormatBeenDeterminedForFormat(format));
    this->getFormatInfo(format).fStencilFormatIndex =
            index < 0 ? FormatInfo::kUnsupported_StencilFormatIndex : index;
}

void GrGLCaps::setColorTypeFormat(GrColorType colorType, GrGLFormat format) {
    int idx = static_cast<int>(colorType);
    SkASSERT(fColorTypeToFormatTable[idx] == GrGLFormat::kUnknown);
    fColorTypeToFormatTable[idx] = format;
}

bool GrGLCaps::canCopyTexSubImage(GrGLFormat dstFmt, bool dstHasMSAA, const GrTextureType* dstTy,
                                  GrGLFormat srcFmt, bool srcHasMSAA, const GrTextureType* srcTy) const {
    return skia_rs_ganesh_gl_core_caps_can_copy_tex_sub_image(
            static_cast<uint32_t>(effective_standard(fStandard)),
            fAllowBGRA8CopyTexSubImage, fAllowSRGBCopyTexSubImage,
            static_cast<uint32_t>(dstFmt), this->getFormatDefaultExternalType(dstFmt),
            dstHasMSAA, dstTy ? static_cast<int32_t>(*dstTy) : -1,
            static_cast<uint32_t>(srcFmt), this->getFormatDefaultExternalType(srcFmt),
            srcHasMSAA, srcTy ? static_cast<int32_t>(*srcTy) : -1,
            this->canFormatBeFBOColorAttachment(srcFmt));
}

bool GrGLCaps::canCopyAsBlit(GrGLFormat dstFmt, int dstSamples, const GrTextureType* dstTy,
                             GrGLFormat srcFmt, int srcSamples, const GrTextureType* srcTy,
                             const SkRect& srcBounds, bool srcBoundsExact,
                             const SkIRect& srcRect, const SkIRect& dstRect) const {
    return skia_rs_ganesh_gl_core_caps_can_copy_as_blit(
            fBlitFramebufferFlags, this->useDrawInsteadOfAllRenderTargetWrites(),
            static_cast<uint32_t>(dstFmt), this->canFormatBeFBOColorAttachment(dstFmt),
            dstSamples, dstTy ? static_cast<int32_t>(*dstTy) : -1,
            static_cast<uint32_t>(srcFmt), this->canFormatBeFBOColorAttachment(srcFmt),
            srcSamples, srcTy ? static_cast<int32_t>(*srcTy) : -1,
            srcBounds.fLeft, srcBounds.fTop, srcBounds.fRight, srcBounds.fBottom, srcBoundsExact,
            srcRect.fLeft, srcRect.fTop, srcRect.fRight, srcRect.fBottom,
            dstRect.fLeft, dstRect.fTop, dstRect.fRight, dstRect.fBottom);
}

bool GrGLCaps::canCopyAsDraw(GrGLFormat dstFmt, bool srcIsTexturable, bool scalingCopy) const {
    return skia_rs_ganesh_gl_core_caps_can_copy_as_draw(
            this->isFormatRenderable(dstFmt, 1), srcIsTexturable,
            fDisableScalingCopyAsDraws, scalingCopy);
}

bool GrGLCaps::onCanCopySurface(const GrSurfaceProxy* dst, const SkIRect& dstRect,
                                const GrSurfaceProxy* src, const SkIRect& srcRect) const {
    if (src->isProtected() == GrProtected::kYes && dst->isProtected() != GrProtected::kYes) {
        return false;
    }
    int dstSamples = dst->asRenderTargetProxy() ? dst->asRenderTargetProxy()->numSamples() : 0;
    int srcSamples = src->asRenderTargetProxy() ? src->asRenderTargetProxy()->numSamples() : 0;
    const GrTextureProxy* dstTex = dst->asTextureProxy();
    const GrTextureProxy* srcTex = src->asTextureProxy();
    GrTextureType dstTy = dstTex ? dstTex->textureType() : GrTextureType::kNone;
    GrTextureType srcTy = srcTex ? srcTex->textureType() : GrTextureType::kNone;
    const GrTextureType* dstTyPtr = dstTex ? &dstTy : nullptr;
    const GrTextureType* srcTyPtr = srcTex ? &srcTy : nullptr;
    auto dstFmt = GrBackendFormats::AsGLFormat(dst->backendFormat());
    auto srcFmt = GrBackendFormats::AsGLFormat(src->backendFormat());
    bool scaling = srcRect.size() != dstRect.size();
    if (!scaling && this->canCopyTexSubImage(dstFmt, has_msaa_render_buffer(dst, *this), dstTyPtr,
                                             srcFmt, has_msaa_render_buffer(src, *this), srcTyPtr)) {
        return true;
    }
    return this->canCopyAsBlit(dstFmt, dstSamples, dstTyPtr, srcFmt, srcSamples, srcTyPtr,
                               src->getBoundsRect(), src->priv().isExact(), srcRect, dstRect) ||
           this->canCopyAsDraw(dstFmt, SkToBool(srcTex), scaling);
}

GrCaps::DstCopyRestrictions GrGLCaps::getDstCopyRestrictions(const GrRenderTargetProxy* src,
                                                             GrColorType colorType) const {
    const auto* texProxy = src->asTextureProxy();
    auto srcFmt = GrBackendFormats::AsGLFormat(src->backendFormat());
    auto res = skia_rs_ganesh_gl_core_caps_get_dst_copy_restrictions(
            texProxy != nullptr, this->isFormatAsColorTypeRenderable(colorType, src->backendFormat()),
            static_cast<uint32_t>(texProxy ? texProxy->textureType() : GrTextureType::kNone),
            src->numSamples(), static_cast<uint32_t>(srcFmt),
            this->canFormatBeFBOColorAttachment(srcFmt), this->usesMSAARenderBuffers(),
            fBlitFramebufferFlags);
    DstCopyRestrictions out = {};
    if (res.rects_must_match) { out.fRectsMustMatch = GrSurfaceProxy::RectsMustMatch::kYes; }
    out.fMustCopyWholeSrc = res.must_copy_whole_src;
    return out;
}

void GrGLCaps::onApplyOptionsOverrides(const GrContextOptions& options) {
    bool progBin = fProgramBinarySupport;
    bool skipErr = fSkipErrorChecks;
    skia_rs_ganesh_gl_core_caps_apply_options_overrides(
            static_cast<uint32_t>(options.fShaderCacheStrategy),
            static_cast<uint32_t>(options.fSkipGLErrorChecks), &progBin, &skipErr);
    fProgramBinarySupport = progBin;
    fSkipErrorChecks = skipErr;
}

bool GrGLCaps::onSurfaceSupportsWritePixels(const GrSurface* surface) const {
    auto tex = static_cast<const GrGLTexture*>(surface->asTexture());
    auto rt = surface->asRenderTarget();
    return skia_rs_ganesh_gl_core_caps_surface_supports_write_pixels(
            fDisallowTexSubImageForUnormConfigTexturesEverBoundToFBO,
            fUseDrawInsteadOfAllRenderTargetWrites, this->usesMSAARenderBuffers(),
            tex != nullptr, tex ? tex->hasBaseLevelBeenBoundToFBO() : false,
            rt != nullptr, rt ? rt->numSamples() : 0);
}

GrCaps::SurfaceReadPixelsSupport GrGLCaps::surfaceSupportsReadPixels(const GrSurface* surface) const {
    auto tex = static_cast<const GrGLTexture*>(surface->asTexture());
    auto rt = static_cast<const GrGLRenderTarget*>(surface->asRenderTarget());
    return static_cast<SurfaceReadPixelsSupport>(skia_rs_ganesh_gl_core_caps_surface_supports_read_pixels(
            surface->isProtected(), tex != nullptr, tex ? tex->target() : 0,
            tex ? static_cast<uint32_t>(tex->format()) : 0, rt != nullptr,
            rt ? rt->numSamples() : 0, rt && rt->asTexture() != nullptr));
}

GrCaps::SupportedRead GrGLCaps::onSupportedReadPixelsColorType(
        GrColorType srcColorType, const GrBackendFormat& srcBackendFormat,
        GrColorType dstColorType) const {
    auto comp = GrBackendFormatToCompressionType(srcBackendFormat);
    if (comp != SkTextureCompressionType::kNone) {
        return {static_cast<GrColorType>(
                        skia_rs_ganesh_gl_core_caps_compressed_read_pixels_color_type(
                                static_cast<uint32_t>(comp))), 0};
    }
    const auto& fi = this->getFormatInfo(GrBackendFormats::AsGLFormat(srcBackendFormat));
    for (int i = 0; i < fi.fColorTypeInfoCount; ++i) {
        if (fi.fColorTypeInfos[i].fColorType == srcColorType) {
            const auto& ct = fi.fColorTypeInfos[i];
            SkiaRsGlExternalIoEntry entries[4];
            int n = std::min(ct.fExternalIOFormatCount, 4);
            for (int j = 0; j < n; ++j) {
                const auto& io = ct.fExternalIOFormats[j];
                entries[j] = {static_cast<uint32_t>(io.fColorType), io.fExternalType,
                              io.fExternalTexImageFormat, io.fExternalReadFormat,
                              io.fRequiresImplementationReadQuery};
            }
            auto r = skia_rs_ganesh_gl_core_caps_resolve_supported_read_pixels(
                    fi.fFlags, fi.fHaveQueriedImplementationReadSupport,
                    fPadRG88TransferAlignment, static_cast<uint32_t>(dstColorType), entries, n);
            return {static_cast<GrColorType>(r.color_type), r.offset_alignment_for_transfer_buffer};
        }
    }
    return {GrColorType::kUnknown, 0};
}

GrCaps::SupportedWrite GrGLCaps::supportedWritePixelsColorType(
        GrColorType surfaceColorType, const GrBackendFormat& surfaceFormat,
        GrColorType srcColorType) const {
    const auto& fi = this->getFormatInfo(GrBackendFormats::AsGLFormat(surfaceFormat));
    for (int i = 0; i < fi.fColorTypeInfoCount; ++i) {
        if (fi.fColorTypeInfos[i].fColorType == surfaceColorType) {
            const auto& ct = fi.fColorTypeInfos[i];
            SkiaRsGlExternalIoEntry entries[4];
            int n = std::min(ct.fExternalIOFormatCount, 4);
            for (int j = 0; j < n; ++j) {
                const auto& io = ct.fExternalIOFormats[j];
                entries[j] = {static_cast<uint32_t>(io.fColorType), io.fExternalType,
                              io.fExternalTexImageFormat, io.fExternalReadFormat,
                              io.fRequiresImplementationReadQuery};
            }
            auto r = skia_rs_ganesh_gl_core_caps_resolve_supported_write_pixels(
                    fi.fFlags, static_cast<uint32_t>(srcColorType), entries, n);
            return {static_cast<GrColorType>(r.color_type), r.offset_alignment_for_transfer_buffer};
        }
    }
    return {GrColorType::kUnknown, (fi.fFlags & FormatInfo::kTransfers_Flag) ? 1u : 0u};
}

bool GrGLCaps::programBinaryFormatIsValid(GrGLenum fmt) const {
    return std::find(fProgramBinaryFormats.begin(), fProgramBinaryFormats.end(), fmt) !=
           fProgramBinaryFormats.end();
}
bool GrGLCaps::onIsWindowRectanglesSupportedForRT(const GrBackendRenderTarget& rt) const {
    GrGLFramebufferInfo fbInfo;
    SkAssertResult(GrBackendRenderTargets::GetGLFramebufferInfo(rt, &fbInfo));
    return fbInfo.fFBOID != 0;
}
bool GrGLCaps::isFormatSRGB(const GrBackendFormat& fmt) const {
    return GrBackendFormats::AsGLFormat(fmt) == GrGLFormat::kSRGB8_ALPHA8;
}
bool GrGLCaps::isFormatTexturable(const GrBackendFormat& fmt, GrTextureType ty) const {
    return !(ty == GrTextureType::kRectangle && !this->rectangleTextureSupport()) &&
           this->isFormatTexturable(GrBackendFormats::AsGLFormat(fmt));
}
bool GrGLCaps::isFormatTexturable(GrGLFormat fmt) const {
    return SkToBool(this->getFormatInfo(fmt).fFlags & FormatInfo::kTexturable_Flag);
}
bool GrGLCaps::isFormatAsColorTypeRenderable(GrColorType ct, const GrBackendFormat& fmt,
                                             int sampleCount) const {
    if ((fmt.textureType() == GrTextureType::kRectangle && !this->rectangleTextureSupport()) ||
        fmt.textureType() == GrTextureType::kExternal) { return false; }
    auto f = GrBackendFormats::AsGLFormat(fmt);
    return SkToBool(this->getFormatInfo(f).colorTypeFlags(ct) & ColorTypeInfo::kRenderable_Flag) &&
           this->isFormatRenderable(f, sampleCount);
}
bool GrGLCaps::isFormatRenderable(const GrBackendFormat& fmt, int sampleCount) const {
    if ((fmt.textureType() == GrTextureType::kRectangle && !this->rectangleTextureSupport()) ||
        fmt.textureType() == GrTextureType::kExternal) { return false; }
    return this->isFormatRenderable(GrBackendFormats::AsGLFormat(fmt), sampleCount);
}
int GrGLCaps::getRenderTargetSampleCount(int req, GrGLFormat fmt) const {
    const auto& sc = this->getFormatInfo(fmt).fColorSampleCounts;
    return skia_rs_ganesh_gl_core_caps_get_rt_sample_count(
            req, sc.begin(), static_cast<size_t>(sc.size()),
            fDriverBugWorkarounds.max_msaa_sample_count_4);
}
int GrGLCaps::maxRenderTargetSampleCount(GrGLFormat fmt) const {
    const auto& sc = this->getFormatInfo(fmt).fColorSampleCounts;
    return skia_rs_ganesh_gl_core_caps_max_rt_sample_count(
            sc.begin(), static_cast<size_t>(sc.size()),
            fDriverBugWorkarounds.max_msaa_sample_count_4);
}
bool GrGLCaps::canFormatBeFBOColorAttachment(GrGLFormat fmt) const {
    return SkToBool(this->getFormatInfo(fmt).fFlags & FormatInfo::kFBOColorAttachment_Flag);
}
bool GrGLCaps::isFormatCopyable(const GrBackendFormat& fmt) const {
    return this->canFormatBeFBOColorAttachment(GrBackendFormats::AsGLFormat(fmt));
}
bool GrGLCaps::formatSupportsTexStorage(GrGLFormat fmt) const {
    return SkToBool(this->getFormatInfo(fmt).fFlags & FormatInfo::kUseTexStorage_Flag);
}

bool GrGLCaps::shouldQueryImplementationReadSupport(GrGLFormat format) const {
    const auto& fi = const_cast<GrGLCaps*>(this)->getFormatInfo(format);
    if (!fi.fHaveQueriedImplementationReadSupport) {
        bool needQuery = false;
        for (int i = 0; i < fi.fColorTypeInfoCount && !needQuery; ++i) {
            for (int j = 0; j < fi.fColorTypeInfos[i].fExternalIOFormatCount; ++j) {
                if (fi.fColorTypeInfos[i].fExternalIOFormats[j].fRequiresImplementationReadQuery) {
                    needQuery = true; break;
                }
            }
        }
        if (!needQuery) { const_cast<FormatInfo&>(fi).fHaveQueriedImplementationReadSupport = true; }
    }
    return !fi.fHaveQueriedImplementationReadSupport;
}

void GrGLCaps::didQueryImplementationReadSupport(GrGLFormat format, GrGLenum readFormat,
                                                 GrGLenum readType) const {
    auto& fi = const_cast<GrGLCaps*>(this)->getFormatInfo(format);
    for (int i = 0; i < fi.fColorTypeInfoCount; ++i) {
        for (int j = 0; j < fi.fColorTypeInfos[i].fExternalIOFormatCount; ++j) {
            auto& io = fi.fColorTypeInfos[i].fExternalIOFormats[j];
            if (io.fRequiresImplementationReadQuery &&
                (io.fExternalReadFormat != readFormat || io.fExternalType != readType)) {
                io.fExternalReadFormat = 0;
            }
        }
    }
    fi.fHaveQueriedImplementationReadSupport = true;
}

bool GrGLCaps::onAreColorTypeAndFormatCompatible(GrColorType ct, const GrBackendFormat& fmt) const {
    if (fmt.textureType() == GrTextureType::kExternal) { return true; }
    const auto& info = this->getFormatInfo(GrBackendFormats::AsGLFormat(fmt));
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == ct) { return true; }
    }
    return false;
}

GrBackendFormat GrGLCaps::onGetDefaultBackendFormat(GrColorType ct) const {
    auto fmt = this->getFormatFromColorType(ct);
    return fmt == GrGLFormat::kUnknown ? GrBackendFormat()
                                       : GrBackendFormats::MakeGL(GrGLFormatToEnum(fmt), GR_GL_TEXTURE_2D);
}

GrBackendFormat GrGLCaps::getBackendFormatFromCompressionType(SkTextureCompressionType comp) const {
    GrGLenum e = skia_rs_ganesh_gl_core_caps_gl_enum_from_compression_type(
            static_cast<uint32_t>(comp),
            this->isFormatTexturable(GrGLFormat::kCOMPRESSED_RGB8_ETC2),
            this->isFormatTexturable(GrGLFormat::kCOMPRESSED_ETC1_RGB8),
            this->isFormatTexturable(GrGLFormat::kCOMPRESSED_RGB8_BC1),
            this->isFormatTexturable(GrGLFormat::kCOMPRESSED_RGBA8_BC1));
    return e == 0 ? GrBackendFormat() : GrBackendFormats::MakeGL(e, GR_GL_TEXTURE_2D);
}

skgpu::Swizzle GrGLCaps::onGetReadSwizzle(const GrBackendFormat& fmt, GrColorType ct) const {
    const auto& info = this->getFormatInfo(GrBackendFormats::AsGLFormat(fmt));
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == ct) { return info.fColorTypeInfos[i].fReadSwizzle; }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.", (int)ct, (int)GrBackendFormats::AsGLFormat(fmt));
    return {};
}

skgpu::Swizzle GrGLCaps::getWriteSwizzle(const GrBackendFormat& fmt, GrColorType ct) const {
    const auto& info = this->getFormatInfo(GrBackendFormats::AsGLFormat(fmt));
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == ct) { return info.fColorTypeInfos[i].fWriteSwizzle; }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.", (int)ct, (int)GrBackendFormats::AsGLFormat(fmt));
    return {};
}

GrDstSampleFlags GrGLCaps::onGetDstSampleFlagsForProxy(const GrRenderTargetProxy* rt) const {
    return static_cast<GrDstSampleFlags>(
            skia_rs_ganesh_gl_core_caps_dst_sample_flags_for_proxy(rt->asTextureProxy() != nullptr));
}
bool GrGLCaps::onSupportsDynamicMSAA(const GrRenderTargetProxy*) const { return !fDisallowDynamicMSAA; }
size_t GrGLCaps::maxStencilBytesPerBlock() const {
    uint32_t fmts[4];
    int n = std::min(fStencilFormats.size(), 4);
    for (int i = 0; i < n; ++i) { fmts[i] = static_cast<uint32_t>(fStencilFormats[i]); }
    return skia_rs_ganesh_gl_core_caps_max_stencil_bytes_per_block(fmts, n);
}
uint64_t GrGLCaps::computeFormatKey(const GrBackendFormat& fmt) const {
    return static_cast<uint64_t>(GrBackendFormats::AsGLFormat(fmt));
}
GrProgramDesc GrGLCaps::makeDesc(GrRenderTarget*, const GrProgramInfo& programInfo,
                                 ProgramDescOverrideFlags overrideFlags) const {
    SkASSERT(overrideFlags == ProgramDescOverrideFlags::kNone);
    GrProgramDesc desc;
    GrProgramDesc::Build(&desc, programInfo, *this);
    return desc;
}

#if defined(GPU_TEST_UTILS)
std::vector<GrTest::TestFormatColorTypeCombination> GrGLCaps::getTestingCombinations() const {
    uint32_t stdEff = static_cast<uint32_t>(effective_standard(fStandard));
    size_t count = skia_rs_ganesh_gl_core_caps_get_testing_combinations(
            stdEff, this->rectangleTextureSupport(), nullptr, 0);
    std::vector<SkiaRsGlTestingCombination> raw(count);
    skia_rs_ganesh_gl_core_caps_get_testing_combinations(
            stdEff, this->rectangleTextureSupport(), raw.data(), count);
    std::vector<GrTest::TestFormatColorTypeCombination> combos;
    combos.reserve(count);
    for (const auto& c : raw) {
        combos.push_back({static_cast<GrColorType>(c.color_type),
                          GrBackendFormats::MakeGL(c.gl_format_enum, c.gl_target_enum)});
    }
    return combos;
}
#endif
