/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.16 (`skia-rs-ganesh-gl-core`):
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
#include <memory>
#include <utility>
#include <vector>

namespace {

using FfiHasExtFn = bool (*)(const void*, const char*);

struct FfiGlDriverInfo {
    uint32_t standard;
    uint32_t version;
    uint32_t glsl_version;
    uint32_t vendor;
    uint32_t renderer;
    uint32_t driver;
    uint64_t driver_version;

    uint32_t angle_backend;
    uint32_t angle_vendor;
    uint32_t angle_renderer;
    uint32_t angle_driver;
    uint64_t angle_driver_version;

    uint32_t webgl_vendor;
    uint32_t webgl_renderer;

    bool is_over_command_buffer;
    bool is_running_over_virgl;
};

struct FfiContextGlslAdjustInput {
    FfiGlDriverInfo driver_info;
    uint32_t standard;
    bool disable_driver_correctness_workarounds;
    bool prefer_external_images_over_es3;
    bool is_android;
    int32_t android_api_version;
    bool has_ext_oes_egl_image_external;
    bool has_ext_oes_egl_image_external_essl3;
};

struct FfiExternalIoFormatSpec {
    uint32_t color_type;
    uint32_t external_type;
    uint32_t external_tex_image_format;
    uint32_t external_read_format;
    bool requires_implementation_read_query;
};

struct FfiColorTypeInfoSpec {
    uint32_t color_type;
    uint32_t flags;
    uint16_t read_swizzle_key;
    uint16_t write_swizzle_key;
    uint8_t external_io_format_count;
    FfiExternalIoFormatSpec external_io_formats[2];
};

struct FfiFormatInfoSpec {
    uint32_t flags;
    uint32_t format_type;
    uint32_t compressed_internal_format;
    uint32_t internal_format_for_tex_image_or_storage;
    uint32_t internal_format_for_renderbuffer;
    uint32_t default_external_format;
    uint32_t default_external_type;
    uint32_t default_color_type;
    uint8_t color_type_info_count;
    FfiColorTypeInfoSpec color_type_infos[4];
};

struct FfiGlCapsInitInput {
    FfiGlDriverInfo driver_info;
    uint32_t glsl_generation;

    int32_t max_fragment_uniform_raw;
    int32_t context_profile_mask;
    int32_t max_vertex_attributes;
    int32_t context_flags;
    int32_t max_texture_image_units;
    int32_t client_arrays_enabled;
    float max_texture_max_anisotropy;
    int32_t max_texture_size;
    int32_t max_renderbuffer_size;
    int32_t max_window_rectangles;
    int32_t num_program_binary_formats;
    bool high_float_is_fp32;
    bool medium_float_is_fp32;
    bool has_start_and_end_tiling_funcs;

    int32_t initial_buffer_map_threshold;
    bool avoid_stencil_buffers;
    bool disable_driver_correctness_workarounds;
    bool do_manual_mipmapping_option;
    bool always_use_tex_storage_when_available;
    bool allow_msaa_on_new_intel;

    bool wb_pack_parameters_workaround_with_pack_buffer;
    bool wb_disable_discard_framebuffer;
    bool wb_gl_clear_broken;
    bool wb_disallow_large_instanced_draw;
    bool wb_disable_blend_equation_advanced;

    bool is_android;
    bool android_api_at_least_26;
    bool is_android_framework;
    bool is_mac;
    bool is_mac_tsan;
    bool is_ios;
    bool is_win;
};

struct FfiGlCapsResolved {
    uint32_t standard;
    int32_t max_fragment_uniform_vectors;
    float max_texture_max_anisotropy;
    uint32_t ms_fbo_type;
    uint32_t invalidate_fb_type;
    uint32_t invalidate_buffer_type;
    uint32_t map_buffer_type;
    uint32_t transfer_buffer_type;
    uint32_t fence_type;
    uint32_t timer_query_type;
    uint32_t multi_draw_type;
    uint32_t regenerate_mipmap_type;
    uint32_t blit_framebuffer_flags;
    int32_t max_instances_per_draw_without_crashing;

    bool pack_flip_y_support;
    bool texture_usage_support;
    bool imaging_support;
    bool vertex_array_object_support;
    bool debug_support;
    bool es2_compatibility_support;
    bool strict_protectedness;
    bool draw_range_elements_support;
    bool base_vertex_base_instance_support;
    bool is_core_profile;
    bool bind_frag_data_location_support;
    bool bind_uniform_location_support;
    bool rectangle_texture_support;
    bool mipmap_level_control_support;
    bool mipmap_lod_control_support;
    bool clear_texture_support;
    bool program_binary_support;
    bool program_parameter_support;
    bool sampler_object_support;
    bool use_sampler_objects;
    bool texture_swizzle_support;
    bool tiled_rendering_support;
    bool fence_sync_support;
    bool fb_fetch_requires_enable_per_sample;
    bool srgb_write_control;
    bool skip_error_checks;
    bool client_can_disable_multisample;

    bool do_manual_mipmapping;
    bool clear_to_boundary_values_is_broken;
    bool draw_arrays_base_vertex_is_broken;
    bool disallow_tex_sub_image_for_unorm_config_textures_ever_bound_to_fbo;
    bool use_draw_instead_of_all_render_target_writes;
    bool requires_cull_face_enable_disable_when_drawing_lines_after_non_lines;
    bool dont_set_base_or_max_level_for_external_textures;
    bool never_disable_color_writes;
    bool must_set_any_tex_parameter_to_enable_mipmapping;
    bool allow_bgra8_copy_tex_sub_image;
    bool allow_srgb_copy_tex_sub_image;
    bool disallow_dynamic_msaa;
    bool must_reset_blend_func_between_dual_source_and_disable;
    bool bind_texture0_when_changing_texture_fbo_multisample_count;
    bool rebind_color_attachment_after_check_framebuffer_status;
    bool bind_default_framebuffer_on_present;
    bool flush_before_write_pixels;
    bool disable_scaling_copy_as_draws;
    bool pad_rg88_transfer_alignment;

    int32_t max_vertex_attributes;
    int32_t max_texture_size;
    int32_t max_render_target_size;
    int32_t max_preferred_render_target_size;
    int32_t max_window_rectangles;
    int32_t buffer_map_threshold;
    uint32_t blend_equation_support;
    uint32_t adv_blend_eq_disable_flags;
    uint32_t map_buffer_flags;
    uint32_t supported_gpu_stats;

    bool write_pixels_row_bytes_support;
    bool read_pixels_row_bytes_support;
    bool transfer_pixels_to_row_bytes_support;
    bool texture_barrier_support;
    bool sample_locations_support;
    bool use_primitive_restart;
    bool prefer_fullscreen_clears;
    bool discard_stencil_values_after_render_pass;
    bool clears_are_faster_than_loads;
    bool draw_instanced_support;
    bool clamp_to_border_support;
    bool supports_ahardware_buffer_images;
    bool must_sync_gpu_during_abandon;
    bool supports_protected_content;
    bool conservative_raster_support;
    bool wireframe_support;
    bool prefer_client_side_dynamic_buffers;
    bool msaa_resolves_automatically;
    bool transfer_from_buffer_to_texture_support;
    bool transfer_from_surface_to_buffer_support;
    bool transfer_from_buffer_to_buffer_support;
    bool npot_texture_tile_support;
    bool mipmap_support;
    bool aniso_support;
    bool gpu_tracing_support;
    bool reuse_scratch_textures;
    bool set_prefer_vram_use_over_flushes;
    bool prefer_vram_use_over_flushes;
    bool must_clear_uploaded_buffer_data;
    bool should_initialize_textures;
    bool oversized_stencil_support;
    bool native_draw_indirect_support;
    bool use_client_side_indirect_buffers;
    bool backend_semaphore_support;
    bool semaphore_support;
    bool finished_proc_async_callback_support;
    bool cross_context_texture_support;
    bool half_float_vertex_attribute_support;
    bool dynamic_state_array_geometry_processor_texture_support;
    bool should_collapse_src_over_to_src_when_able;
    bool avoid_large_index_buffer_draws;
    bool avoid_dithering;
    bool enforce_image_footprint_fits_in_32_bits;
    bool perform_color_clears_as_draws;
    bool perform_stencil_clears_as_draws;
    bool disable_perspective_sdf_text;
    bool disable_tessellation_path_renderer;
    bool native_draw_indexed_indirect_is_broken;
    bool avoid_line_draws;
    bool avoid_reordering_render_tasks;
    bool avoid_stencil_buffers;

    bool set_wb_flush_queries_before_deleting_or_unbinding_fbo;
    bool set_wb_ensure_previous_framebuffer_not_deleted;

    uint32_t sc_glsl_generation;
    uint32_t sc_adv_blend_eq_interaction;
    int32_t sc_max_fragment_samplers;
    uint8_t sc_fb_fetch_color_name_id;
    uint8_t sc_fb_fetch_extension_str_id;
    uint8_t sc_noperspective_extension_str_id;
    uint8_t sc_sample_variables_extension_str_id;
    uint8_t sc_shader_derivative_extension_str_id;
    uint8_t sc_secondary_output_extension_str_id;
    uint8_t sc_external_texture_extension_str_id;
    uint8_t sc_second_external_texture_extension_str_id;

    bool sc_fb_fetch_needs_custom_output;
    bool sc_fb_fetch_support;
    bool sc_dst_read_in_shader_support;
    bool sc_uses_precision_modifiers;
    bool sc_flat_interpolation_support;
    bool sc_prefer_flat_interpolation;
    bool sc_noperspective_interpolation_support;
    bool sc_sample_mask_support;
    bool sc_external_texture_support;
    bool sc_vertex_id_support;
    bool sc_infinity_support;
    bool sc_nonconstant_array_index_support;
    bool sc_bit_manipulation_support;
    bool sc_float_is_32_bits;
    bool sc_half_is_32_bits;
    bool sc_has_low_fragment_precision;
    bool sc_builtin_fma_support;
    bool sc_builtin_determinant_support;
    bool sc_dual_source_blending_support;
    bool sc_shader_derivative_support;
    bool sc_explicit_texture_lod_support;
    bool sc_integer_support;
    bool sc_nonsquare_matrix_support;
    bool sc_inverse_hyperbolic_support;
    bool sc_rewrite_switch_statements;
    bool sc_can_use_void_in_sequence_expressions;
    bool sc_can_use_min_and_abs_together;
    bool sc_can_use_fract_for_negative_values;
    bool sc_must_force_negated_atan_param_to_float;
    bool sc_must_force_negated_ldexp_param_to_multiply;
    bool sc_must_do_op_between_floor_and_abs;
    bool sc_requires_local_output_color_for_fb_fetch;
    bool sc_must_obfuscate_uniform_color;
    bool sc_perlin_noise_rounding_fix;
    bool sc_avoid_dfdx_for_gradients_when_possible;
    bool sc_must_guard_division_even_after_explicit_zero_check;
    bool sc_rewrite_matrix_comparisons;
    bool sc_can_use_frag_coord;
    bool sc_must_write_to_frag_color;
    bool sc_remove_const_from_function_parameters;
    bool sc_no_default_precision_for_external_samplers;

    uint8_t stencil_format_count;
    uint32_t stencil_formats[4];

    FfiFormatInfoSpec format_table[kGrGLColorFormatCount];
    uint32_t color_type_to_format[kGrColorTypeCnt];
};

static_assert(kGrGLColorFormatCount == 25);
static_assert(kGrColorTypeCnt == 37);

struct FfiDstCopyRestrictionsResult {
    bool rects_must_match;
    bool must_copy_whole_src;
};

struct FfiSupportedReadWriteResult {
    uint32_t color_type;
    size_t offset_alignment_for_transfer_buffer;
};

struct FfiExternalIoEntry {
    uint32_t color_type;
    uint32_t external_type;
    uint32_t external_tex_image_format;
    uint32_t external_read_format;
    bool requires_implementation_read_query;
};

struct FfiTestingCombination {
    uint32_t color_type;
    uint32_t gl_format_enum;
    uint32_t gl_target_enum;
};

extern "C" {
bool skia_rs_ganesh_gl_core_context_resolve_glsl_generation(
        const FfiContextGlslAdjustInput* input, uint32_t* out_gen);

const char* skia_rs_ganesh_gl_core_caps_glsl_version_decl_string(
        uint32_t standard, uint32_t glsl_gen, bool is_core_profile);
const char* skia_rs_ganesh_gl_core_caps_static_str(uint8_t id);
bool skia_rs_ganesh_gl_core_caps_should_query_shader_precision(
        uint32_t standard, uint32_t version, bool has_arb_es2_compat);
bool skia_rs_ganesh_gl_core_caps_eval_float_fp32(
        int32_t frag_r0, int32_t frag_r1, int32_t frag_bits,
        int32_t vert_r0, int32_t vert_r1, int32_t vert_bits);
size_t skia_rs_ganesh_gl_core_caps_offset_alignment_for_transfer_buffer(uint32_t external_type);
bool skia_rs_ganesh_gl_core_caps_should_query_aniso(
        uint32_t standard, uint32_t version, FfiHasExtFn has_ext_cb, const void* has_ext_ctx);
bool skia_rs_ganesh_gl_core_caps_should_query_program_binary(
        uint32_t standard, uint32_t version, FfiHasExtFn has_ext_cb, const void* has_ext_ctx);
bool skia_rs_ganesh_gl_core_caps_should_query_internalformat_samples(
        uint32_t standard, uint32_t version, FfiHasExtFn has_ext_cb, const void* has_ext_ctx);
void skia_rs_ganesh_gl_core_caps_resolve(
        const FfiGlCapsInitInput* input, FfiHasExtFn has_ext_cb, const void* has_ext_ctx,
        FfiGlCapsResolved* out);
size_t skia_rs_ganesh_gl_core_caps_compute_sample_counts(
        uint32_t format_flags, bool use_internalformat_query, uint32_t ms_fbo_type,
        int32_t raw_max_sample_cnt, bool is_ios_simulator,
        const int32_t* queried_counts, size_t queried_len,
        int32_t* out_counts, size_t out_cap);
int32_t skia_rs_ganesh_gl_core_caps_get_rt_sample_count(
        int32_t requested, const int32_t* counts, size_t len, bool max_msaa_4);
int32_t skia_rs_ganesh_gl_core_caps_max_rt_sample_count(
        const int32_t* counts, size_t len, bool max_msaa_4);
void skia_rs_ganesh_gl_core_caps_apply_options_overrides(
        uint32_t shader_cache_strategy, uint32_t skip_gl_error_checks_opt,
        bool* program_binary_support, bool* skip_error_checks);
bool skia_rs_ganesh_gl_core_caps_can_copy_tex_sub_image(
        uint32_t standard, bool allow_bgra8_copy, bool allow_srgb_copy,
        uint32_t dst_format, uint32_t dst_default_ext_type, bool dst_has_msaa_rb,
        int32_t dst_tex_type, uint32_t src_format, uint32_t src_default_ext_type,
        bool src_has_msaa_rb, int32_t src_tex_type, bool src_can_be_fbo_attachment);
bool skia_rs_ganesh_gl_core_caps_can_copy_as_blit(
        uint32_t blit_flags, bool use_draw_instead_of_all_rt_writes,
        uint32_t dst_format, bool dst_can_be_fbo, int32_t dst_sample_cnt, int32_t dst_tex_type,
        uint32_t src_format, bool src_can_be_fbo, int32_t src_sample_cnt, int32_t src_tex_type,
        float src_bounds_l, float src_bounds_t, float src_bounds_r, float src_bounds_b,
        bool src_bounds_exact,
        int32_t src_l, int32_t src_t, int32_t src_r, int32_t src_b,
        int32_t dst_l, int32_t dst_t, int32_t dst_r, int32_t dst_b);
bool skia_rs_ganesh_gl_core_caps_can_copy_as_draw(
        bool dst_is_renderable_1x, bool src_is_texturable,
        bool disable_scaling_copy_as_draws, bool scaling_copy);
FfiDstCopyRestrictionsResult skia_rs_ganesh_gl_core_caps_get_dst_copy_restrictions(
        bool src_is_texture, bool src_format_renderable_for_ct, uint32_t src_tex_type,
        int32_t src_num_samples, uint32_t src_format, bool src_can_be_fbo,
        bool uses_msaa_render_buffers, uint32_t blit_flags);
bool skia_rs_ganesh_gl_core_caps_surface_supports_write_pixels(
        bool disallow_tex_sub_image_ever_bound_to_fbo, bool use_draw_instead_of_all_rt_writes,
        bool uses_msaa_render_buffers, bool is_texture, bool has_base_level_been_bound_to_fbo,
        bool is_render_target, int32_t rt_num_samples);
uint32_t skia_rs_ganesh_gl_core_caps_surface_supports_read_pixels(
        bool is_protected, bool is_texture, uint32_t tex_target, uint32_t tex_format,
        bool is_render_target, int32_t rt_num_samples, bool rt_as_texture);
uint32_t skia_rs_ganesh_gl_core_caps_compressed_read_pixels_color_type(uint32_t compression);
FfiSupportedReadWriteResult skia_rs_ganesh_gl_core_caps_resolve_supported_read_pixels(
        uint32_t format_flags, bool have_queried_impl_read, bool pad_rg88_transfer_alignment,
        uint32_t dst_color_type, const FfiExternalIoEntry* entries, size_t count);
FfiSupportedReadWriteResult skia_rs_ganesh_gl_core_caps_resolve_supported_write_pixels(
        uint32_t format_flags, uint32_t src_color_type,
        const FfiExternalIoEntry* entries, size_t count);
uint32_t skia_rs_ganesh_gl_core_caps_gl_enum_from_compression_type(
        uint32_t compression, bool etc2_texturable, bool etc1_texturable,
        bool bc1_rgb_texturable, bool bc1_rgba_texturable);
uint32_t skia_rs_ganesh_gl_core_caps_dst_sample_flags_for_proxy(bool is_texture_proxy);
size_t skia_rs_ganesh_gl_core_caps_max_stencil_bytes_per_block(
        const uint32_t* formats, size_t len);
size_t skia_rs_ganesh_gl_core_caps_get_testing_combinations(
        uint32_t standard, bool rectangle_texture_support,
        FfiTestingCombination* out, size_t cap);
const char* skia_rs_ganesh_gl_core_caps_enum_name(uint32_t kind, uint32_t value);
}  // extern "C"

FfiGlDriverInfo to_ffi_driver_info(const GrGLDriverInfo& info) {
    FfiGlDriverInfo out;
    out.standard = static_cast<uint32_t>(info.fStandard);
    out.version = info.fVersion;
    out.glsl_version = info.fGLSLVersion;
    out.vendor = static_cast<uint32_t>(info.fVendor);
    out.renderer = static_cast<uint32_t>(info.fRenderer);
    out.driver = static_cast<uint32_t>(info.fDriver);
    out.driver_version = info.fDriverVersion;
    out.angle_backend = static_cast<uint32_t>(info.fANGLEBackend);
    out.angle_vendor = static_cast<uint32_t>(info.fANGLEVendor);
    out.angle_renderer = static_cast<uint32_t>(info.fANGLERenderer);
    out.angle_driver = static_cast<uint32_t>(info.fANGLEDriver);
    out.angle_driver_version = info.fANGLEDriverVersion;
    out.webgl_vendor = static_cast<uint32_t>(info.fWebGLVendor);
    out.webgl_renderer = static_cast<uint32_t>(info.fWebGLRenderer);
    out.is_over_command_buffer = info.fIsOverCommandBuffer;
    out.is_running_over_virgl = info.fIsRunningOverVirgl;
    return out;
}

bool ctx_info_has_ext_cb(const void* ctx, const char* ext) {
    return static_cast<const GrGLContextInfo*>(ctx)->hasExtension(ext);
}

skgpu::Swizzle swizzle_from_key(uint16_t key) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto ch = [&](int shift) -> char {
        unsigned idx = (key >> shift) & 0xfU;
        return idx < 6 ? kChars[idx] : 'r';
    };
    return skgpu::Swizzle(ch(0), ch(4), ch(8), ch(12));
}

bool has_msaa_render_buffer(const GrSurfaceProxy* surf, const GrGLCaps& glCaps) {
    const GrRenderTargetProxy* rt = surf->asRenderTargetProxy();
    if (!rt) {
        return false;
    }
    return rt->numSamples() > 1 && glCaps.usesMSAARenderBuffers() && !rt->glRTFBOIDIs0();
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
    if (!interface->validate()) {
        return nullptr;
    }

    ConstructorArgs args;
    args.fDriverInfo = GrGLGetDriverInfo(interface.get());
    if (args.fDriverInfo.fVersion == GR_GL_INVALID_VER) {
        return nullptr;
    }

    FfiContextGlslAdjustInput inp{};
    inp.driver_info = to_ffi_driver_info(args.fDriverInfo);
    inp.standard = static_cast<uint32_t>(effective_standard(interface->fStandard));
    inp.disable_driver_correctness_workarounds = options.fDisableDriverCorrectnessWorkarounds;
    inp.prefer_external_images_over_es3 = options.fPreferExternalImagesOverES3;
#ifdef SK_BUILD_FOR_ANDROID
    inp.is_android = true;
    {
        char androidAPIVersion[PROP_VALUE_MAX];
        int strLength = __system_property_get("ro.build.version.sdk", androidAPIVersion);
        inp.android_api_version = (strLength == 0) ? -1 : atoi(androidAPIVersion);
    }
#else
    inp.is_android = false;
    inp.android_api_version = -1;
#endif
    inp.has_ext_oes_egl_image_external = interface->hasExtension("GL_OES_EGL_image_external");
    inp.has_ext_oes_egl_image_external_essl3 =
            interface->hasExtension("GL_OES_EGL_image_external_essl3") ||
            interface->hasExtension("OES_EGL_image_external_essl3");

    uint32_t outGen = 0;
    if (!skia_rs_ganesh_gl_core_context_resolve_glsl_generation(&inp, &outGen)) {
        return nullptr;
    }
    args.fGLSLGeneration = static_cast<SkSL::GLSLGeneration>(outGen);
    args.fContextOptions = &options;
    args.fInterface = std::move(interface);

    return std::unique_ptr<GrGLContext>(new GrGLContext(std::move(args)));
}

GrGLContext::~GrGLContext() {}

GrGLContextInfo::GrGLContextInfo(ConstructorArgs&& args) {
    fInterface = std::move(args.fInterface);
    fDriverInfo = args.fDriverInfo;
    fGLSLGeneration = args.fGLSLGeneration;

    fGLCaps = sk_make_sp<GrGLCaps>(*args.fContextOptions, *this, fInterface.get());
}

// ============================================================================
// GrGLCaps.cpp — Non-static free helper functions (preserving exact linkage)
// ============================================================================

const char* get_glsl_version_decl_string(GrGLStandard standard,
                                         SkSL::GLSLGeneration generation,
                                         bool isCoreProfile) {
    return skia_rs_ganesh_gl_core_caps_glsl_version_decl_string(
            static_cast<uint32_t>(effective_standard(standard)),
            static_cast<uint32_t>(generation),
            isCoreProfile);
}

bool is_float_fp32(const GrGLContextInfo& ctxInfo, const GrGLInterface* gli, GrGLenum precision) {
    if (!skia_rs_ganesh_gl_core_caps_should_query_shader_precision(
                static_cast<uint32_t>(effective_standard(ctxInfo.standard())),
                ctxInfo.version(),
                ctxInfo.hasExtension("GL_ARB_ES2_compatibility"))) {
        return true;
    }
    GrGLint fragRange[2], fragBits;
    GR_GL_GetShaderPrecisionFormat(gli, GR_GL_FRAGMENT_SHADER, precision, fragRange, &fragBits);
    GrGLint vertRange[2], vertBits;
    GR_GL_GetShaderPrecisionFormat(gli, GR_GL_VERTEX_SHADER, precision, vertRange, &vertBits);
    return skia_rs_ganesh_gl_core_caps_eval_float_fp32(
            fragRange[0], fragRange[1], fragBits, vertRange[0], vertRange[1], vertBits);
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

    fPackFlipYSupport = false;
    fTextureUsageSupport = false;
    fImagingSupport = false;
    fVertexArrayObjectSupport = false;
    fDebugSupport = false;
    fES2CompatibilitySupport = false;
    fStrictProtectedness = false;
    fDrawRangeElementsSupport = false;
    fBaseVertexBaseInstanceSupport = false;
    fIsCoreProfile = false;
    fBindFragDataLocationSupport = false;
    fRectangleTextureSupport = false;
    fBindUniformLocationSupport = false;
    fMipmapLevelControlSupport = false;
    fMipmapLodControlSupport = false;
    fDoManualMipmapping = false;
    fClearToBoundaryValuesIsBroken = false;
    fClearTextureSupport = false;
    fDrawArraysBaseVertexIsBroken = false;
    fDisallowTexSubImageForUnormConfigTexturesEverBoundToFBO = false;
    fUseDrawInsteadOfAllRenderTargetWrites = false;
    fRequiresCullFaceEnableDisableWhenDrawingLinesAfterNonLines = false;
    fDontSetBaseOrMaxLevelForExternalTextures = false;
    fNeverDisableColorWrites = false;
    fMustSetAnyTexParameterToEnableMipmapping = false;
    fAllowBGRA8CopyTexSubImage = false;
    fAllowSRGBCopyTexSubImage = false;
    fDisallowDynamicMSAA = false;
    fMustResetBlendFuncBetweenDualSourceAndDisable = false;
    fBindTexture0WhenChangingTextureFBOMultisampleCount = false;
    fRebindColorAttachmentAfterCheckFramebufferStatus = false;
    fBindDefaultFramebufferOnPresent = false;
    fFlushBeforeWritePixels = false;
    fDisableScalingCopyAsDraws = false;
    fPadRG88TransferAlignment = false;
    fProgramBinarySupport = false;
    fProgramParameterSupport = false;
    fSamplerObjectSupport = false;
    fUseSamplerObjects = false;
    fTextureSwizzleSupport = false;
    fTiledRenderingSupport = false;
    fFenceSyncSupport = false;
    fFBFetchRequiresEnablePerSample = false;
    fSRGBWriteControl = false;
    fSkipErrorChecks = false;

    fShaderCaps = std::make_unique<GrShaderCaps>();

    this->init(contextOptions, ctxInfo, glInterface);
}

void GrGLCaps::init(const GrContextOptions& contextOptions,
                    const GrGLContextInfo& ctxInfo,
                    const GrGLInterface* gli) {
    GrGLStandard standard = effective_standard(ctxInfo.standard());
    GrGLVersion version = ctxInfo.version();

#if defined(GPU_TEST_UTILS)
    const GrGLubyte* deviceName;
    GR_GL_CALL_RET(gli, deviceName, GetString(GR_GL_RENDERER));
    this->setDeviceName(reinterpret_cast<const char*>(deviceName));
#endif

    // Collect GL-queried state in exact original query order
    FfiGlCapsInitInput inp{};
    // Build driver info from ctxInfo accessors (reconstructs underlying GrGLDriverInfo)
    inp.driver_info.standard = static_cast<uint32_t>(standard);
    inp.driver_info.version = version;
    inp.driver_info.glsl_version = 0;
    // Note: ctxInfo.vendor()/renderer() already redirect to angleVendor()/angleRenderer()
    // when angleBackend() == kOpenGL; placing them in both fields keeps effective_*() identical.
    inp.driver_info.vendor = static_cast<uint32_t>(ctxInfo.vendor());
    inp.driver_info.renderer = static_cast<uint32_t>(ctxInfo.renderer());
    inp.driver_info.driver = static_cast<uint32_t>(ctxInfo.driver());
    inp.driver_info.driver_version = ctxInfo.driverVersion();
    inp.driver_info.angle_backend = static_cast<uint32_t>(ctxInfo.angleBackend());
    inp.driver_info.angle_vendor = static_cast<uint32_t>(ctxInfo.angleVendor());
    inp.driver_info.angle_renderer = static_cast<uint32_t>(ctxInfo.angleRenderer());
    inp.driver_info.angle_driver = static_cast<uint32_t>(ctxInfo.angleDriver());
    inp.driver_info.angle_driver_version = ctxInfo.angleDriverVersion();
    inp.driver_info.webgl_vendor = static_cast<uint32_t>(ctxInfo.webglVendor());
    inp.driver_info.webgl_renderer = static_cast<uint32_t>(ctxInfo.webglRenderer());
    inp.driver_info.is_over_command_buffer = ctxInfo.isOverCommandBuffer();
    inp.driver_info.is_running_over_virgl = ctxInfo.isRunningOverVirgl();
    inp.glsl_generation = static_cast<uint32_t>(ctxInfo.glslGeneration());

    if (GR_IS_GR_GL(standard)) {
        GrGLint max = 0;
        GR_GL_GetIntegerv(gli, GR_GL_MAX_FRAGMENT_UNIFORM_COMPONENTS, &max);
        inp.max_fragment_uniform_raw = max;
        if (version >= GR_GL_VER(3, 2)) {
            GrGLint profileMask = 0;
            GR_GL_GetIntegerv(gli, GR_GL_CONTEXT_PROFILE_MASK, &profileMask);
            inp.context_profile_mask = profileMask;
        }
    } else if (GR_IS_GR_GL_ES(standard) || GR_IS_GR_WEBGL(standard)) {
        GrGLint max = 0;
        GR_GL_GetIntegerv(gli, GR_GL_MAX_FRAGMENT_UNIFORM_VECTORS, &max);
        inp.max_fragment_uniform_raw = max;
    }

    GR_GL_GetIntegerv(gli, GR_GL_MAX_VERTEX_ATTRIBS, &inp.max_vertex_attributes);

    if (ctxInfo.hasExtension("GL_EXT_protected_textures")) {
        GR_GL_GetIntegerv(gli, GR_GL_CONTEXT_FLAGS, &inp.context_flags);
    }

    inp.high_float_is_fp32 = is_float_fp32(ctxInfo, gli, GR_GL_HIGH_FLOAT);
    inp.medium_float_is_fp32 = is_float_fp32(ctxInfo, gli, GR_GL_MEDIUM_FLOAT);

    GR_GL_GetIntegerv(gli, GR_GL_MAX_TEXTURE_IMAGE_UNITS, &inp.max_texture_image_units);

    inp.client_arrays_enabled = GR_GL_TRUE;
    if ((GR_IS_GR_GL(standard) || GR_IS_GR_GL_ES(standard)) &&
        ctxInfo.hasExtension("GL_ANGLE_client_arrays")) {
        GR_GL_GetIntegerv(gli, GR_GL_CLIENT_ARRAYS_ANGLE, &inp.client_arrays_enabled);
    }

    inp.max_texture_max_anisotropy = 1.f;
    if (skia_rs_ganesh_gl_core_caps_should_query_aniso(
                static_cast<uint32_t>(standard), version, ctx_info_has_ext_cb, &ctxInfo)) {
        GR_GL_GetFloatv(gli, GR_GL_MAX_TEXTURE_MAX_ANISOTROPY, &inp.max_texture_max_anisotropy);
    }

    GR_GL_GetIntegerv(gli, GR_GL_MAX_TEXTURE_SIZE, &inp.max_texture_size);
    GR_GL_GetIntegerv(gli, GR_GL_MAX_RENDERBUFFER_SIZE, &inp.max_renderbuffer_size);

    if (ctxInfo.hasExtension("GL_EXT_window_rectangles")) {
        GR_GL_GetIntegerv(gli, GR_GL_MAX_WINDOW_RECTANGLES, &inp.max_window_rectangles);
    }

    if (skia_rs_ganesh_gl_core_caps_should_query_program_binary(
                static_cast<uint32_t>(standard), version, ctx_info_has_ext_cb, &ctxInfo)) {
        GrGLint count = 0;
        GR_GL_GetIntegerv(gli, GR_GL_NUM_PROGRAM_BINARY_FORMATS, &count);
        inp.num_program_binary_formats = count;
        if (count > 0) {
            fProgramBinaryFormats.resize_back(count);
            GR_GL_GetIntegerv(gli,
                              GR_GL_PROGRAM_BINARY_FORMATS,
                              reinterpret_cast<GrGLint*>(fProgramBinaryFormats.data()));
        }
    }

    inp.has_start_and_end_tiling_funcs =
            static_cast<bool>(gli->fFunctions.fStartTiling) &&
            static_cast<bool>(gli->fFunctions.fEndTiling);

    inp.initial_buffer_map_threshold = fBufferMapThreshold;
    inp.avoid_stencil_buffers = contextOptions.fAvoidStencilBuffers;
    inp.disable_driver_correctness_workarounds = contextOptions.fDisableDriverCorrectnessWorkarounds;
    inp.do_manual_mipmapping_option = contextOptions.fDoManualMipmapping;
    inp.always_use_tex_storage_when_available = contextOptions.fAlwaysUseTexStorageWhenAvailable;
    inp.allow_msaa_on_new_intel = contextOptions.fAllowMSAAOnNewIntel;

    inp.wb_pack_parameters_workaround_with_pack_buffer =
            fDriverBugWorkarounds.pack_parameters_workaround_with_pack_buffer;
    inp.wb_disable_discard_framebuffer = fDriverBugWorkarounds.disable_discard_framebuffer;
    inp.wb_gl_clear_broken = fDriverBugWorkarounds.gl_clear_broken;
    inp.wb_disallow_large_instanced_draw = fDriverBugWorkarounds.disallow_large_instanced_draw;
    inp.wb_disable_blend_equation_advanced = fDriverBugWorkarounds.disable_blend_equation_advanced;

#ifdef SK_BUILD_FOR_ANDROID
    inp.is_android = true;
#if __ANDROID_API__ >= 26
    inp.android_api_at_least_26 = true;
#endif
#endif
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    inp.is_android_framework = true;
#endif
#ifdef SK_BUILD_FOR_MAC
    inp.is_mac = true;
#if defined(__has_feature)
#if __has_feature(thread_sanitizer)
    inp.is_mac_tsan = true;
#endif
#endif
#endif
#ifdef SK_BUILD_FOR_IOS
    inp.is_ios = true;
#endif
#ifdef SK_BUILD_FOR_WIN
    inp.is_win = true;
#endif

    // Resolve all GL caps, shader caps, workarounds, stencil formats, and format table in Rust
    auto resolved = std::make_unique<FfiGlCapsResolved>();
    skia_rs_ganesh_gl_core_caps_resolve(
            &inp, ctx_info_has_ext_cb, &ctxInfo, resolved.get());

    const FfiGlCapsResolved& r = *resolved;

    // Copy GrGLCaps fields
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

    fPackFlipYSupport = r.pack_flip_y_support;
    fTextureUsageSupport = r.texture_usage_support;
    fImagingSupport = r.imaging_support;
    fVertexArrayObjectSupport = r.vertex_array_object_support;
    fDebugSupport = r.debug_support;
    fES2CompatibilitySupport = r.es2_compatibility_support;
    fStrictProtectedness = r.strict_protectedness;
    fDrawRangeElementsSupport = r.draw_range_elements_support;
    fBaseVertexBaseInstanceSupport = r.base_vertex_base_instance_support;
    fIsCoreProfile = r.is_core_profile;
    fBindFragDataLocationSupport = r.bind_frag_data_location_support;
    fBindUniformLocationSupport = r.bind_uniform_location_support;
    fRectangleTextureSupport = r.rectangle_texture_support;
    fMipmapLevelControlSupport = r.mipmap_level_control_support;
    fMipmapLodControlSupport = r.mipmap_lod_control_support;
    fClearTextureSupport = r.clear_texture_support;
    fProgramBinarySupport = r.program_binary_support;
    fProgramParameterSupport = r.program_parameter_support;
    fSamplerObjectSupport = r.sampler_object_support;
    fUseSamplerObjects = r.use_sampler_objects;
    fTextureSwizzleSupport = r.texture_swizzle_support;
    fTiledRenderingSupport = r.tiled_rendering_support;
    fFenceSyncSupport = r.fence_sync_support;
    fFBFetchRequiresEnablePerSample = r.fb_fetch_requires_enable_per_sample;
    fSRGBWriteControl = r.srgb_write_control;
    fSkipErrorChecks = r.skip_error_checks;
    fClientCanDisableMultisample = r.client_can_disable_multisample;

    fDoManualMipmapping = r.do_manual_mipmapping;
    fClearToBoundaryValuesIsBroken = r.clear_to_boundary_values_is_broken;
    fDrawArraysBaseVertexIsBroken = r.draw_arrays_base_vertex_is_broken;
    fDisallowTexSubImageForUnormConfigTexturesEverBoundToFBO =
            r.disallow_tex_sub_image_for_unorm_config_textures_ever_bound_to_fbo;
    fUseDrawInsteadOfAllRenderTargetWrites = r.use_draw_instead_of_all_render_target_writes;
    fRequiresCullFaceEnableDisableWhenDrawingLinesAfterNonLines =
            r.requires_cull_face_enable_disable_when_drawing_lines_after_non_lines;
    fDontSetBaseOrMaxLevelForExternalTextures = r.dont_set_base_or_max_level_for_external_textures;
    fNeverDisableColorWrites = r.never_disable_color_writes;
    fMustSetAnyTexParameterToEnableMipmapping = r.must_set_any_tex_parameter_to_enable_mipmapping;
    fAllowBGRA8CopyTexSubImage = r.allow_bgra8_copy_tex_sub_image;
    fAllowSRGBCopyTexSubImage = r.allow_srgb_copy_tex_sub_image;
    fDisallowDynamicMSAA = r.disallow_dynamic_msaa;
    fMustResetBlendFuncBetweenDualSourceAndDisable =
            r.must_reset_blend_func_between_dual_source_and_disable;
    fBindTexture0WhenChangingTextureFBOMultisampleCount =
            r.bind_texture0_when_changing_texture_fbo_multisample_count;
    fRebindColorAttachmentAfterCheckFramebufferStatus =
            r.rebind_color_attachment_after_check_framebuffer_status;
    fBindDefaultFramebufferOnPresent = r.bind_default_framebuffer_on_present;
    fFlushBeforeWritePixels = r.flush_before_write_pixels;
    fDisableScalingCopyAsDraws = r.disable_scaling_copy_as_draws;
    fPadRG88TransferAlignment = r.pad_rg88_transfer_alignment;

    // Copy GrCaps base fields
    fMaxVertexAttributes = r.max_vertex_attributes;
    fMaxTextureSize = r.max_texture_size;
    fMaxRenderTargetSize = r.max_render_target_size;
    fMaxPreferredRenderTargetSize = r.max_preferred_render_target_size;
    fMaxWindowRectangles = r.max_window_rectangles;
    fBufferMapThreshold = r.buffer_map_threshold;
    fBlendEquationSupport = static_cast<BlendEquationSupport>(r.blend_equation_support);
    fAdvBlendEqDisableFlags |= r.adv_blend_eq_disable_flags;
    fMapBufferFlags = r.map_buffer_flags;
    if (r.supported_gpu_stats != 0) {
        fSupportedGpuStats |= static_cast<skgpu::GpuStatsFlags>(r.supported_gpu_stats);
    }

    fWritePixelsRowBytesSupport = r.write_pixels_row_bytes_support;
    fReadPixelsRowBytesSupport = r.read_pixels_row_bytes_support;
    fTransferPixelsToRowBytesSupport = r.transfer_pixels_to_row_bytes_support;
    fTextureBarrierSupport = r.texture_barrier_support;
    fSampleLocationsSupport = r.sample_locations_support;
    fUsePrimitiveRestart = r.use_primitive_restart;
    fPreferFullscreenClears = r.prefer_fullscreen_clears;
    fDiscardStencilValuesAfterRenderPass = r.discard_stencil_values_after_render_pass;
    fClearsAreFasterThanLoads = r.clears_are_faster_than_loads;
    fDrawInstancedSupport = r.draw_instanced_support;
    fClampToBorderSupport = r.clamp_to_border_support;
    if (r.supports_ahardware_buffer_images) {
        fSupportsAHardwareBufferImages = true;
    }
    fMustSyncGpuDuringAbandon = r.must_sync_gpu_during_abandon;
    fSupportsProtectedContent = r.supports_protected_content;
    fConservativeRasterSupport = r.conservative_raster_support;
    fWireframeSupport = r.wireframe_support;
    fPreferClientSideDynamicBuffers = r.prefer_client_side_dynamic_buffers;
    fMSAAResolvesAutomatically = r.msaa_resolves_automatically;
    fTransferFromBufferToTextureSupport = r.transfer_from_buffer_to_texture_support;
    fTransferFromSurfaceToBufferSupport = r.transfer_from_surface_to_buffer_support;
    fTransferFromBufferToBufferSupport = r.transfer_from_buffer_to_buffer_support;
    fNPOTTextureTileSupport = r.npot_texture_tile_support;
    fMipmapSupport = r.mipmap_support;
    fAnisoSupport = r.aniso_support;
    fGpuTracingSupport = r.gpu_tracing_support;
    fReuseScratchTextures = r.reuse_scratch_textures;
    if (r.set_prefer_vram_use_over_flushes) {
        fPreferVRAMUseOverFlushes = r.prefer_vram_use_over_flushes;
    }
    fMustClearUploadedBufferData = r.must_clear_uploaded_buffer_data;
    fShouldInitializeTextures = r.should_initialize_textures;
    fOversizedStencilSupport = r.oversized_stencil_support;
    fNativeDrawIndirectSupport = r.native_draw_indirect_support;
    fUseClientSideIndirectBuffers = r.use_client_side_indirect_buffers;
    fBackendSemaphoreSupport = r.backend_semaphore_support;
    fSemaphoreSupport = r.semaphore_support;
    fFinishedProcAsyncCallbackSupport = r.finished_proc_async_callback_support;
    fCrossContextTextureSupport = r.cross_context_texture_support;
    fHalfFloatVertexAttributeSupport = r.half_float_vertex_attribute_support;
    fDynamicStateArrayGeometryProcessorTextureSupport =
            r.dynamic_state_array_geometry_processor_texture_support;
    fShouldCollapseSrcOverToSrcWhenAble = r.should_collapse_src_over_to_src_when_able;
    fAvoidLargeIndexBufferDraws = r.avoid_large_index_buffer_draws;
    if (r.avoid_dithering) {
        fAvoidDithering = true;
    }
    fEnforceImageFootprintFitsIn32Bits = r.enforce_image_footprint_fits_in_32_bits;
    fPerformColorClearsAsDraws = r.perform_color_clears_as_draws;
    fPerformStencilClearsAsDraws = r.perform_stencil_clears_as_draws;
    fDisablePerspectiveSDFText = r.disable_perspective_sdf_text;
    fDisableTessellationPathRenderer = r.disable_tessellation_path_renderer;
    fNativeDrawIndexedIndirectIsBroken = r.native_draw_indexed_indirect_is_broken;
    fAvoidLineDraws = r.avoid_line_draws;
    fAvoidReorderingRenderTasks = r.avoid_reordering_render_tasks;

    if (r.set_wb_flush_queries_before_deleting_or_unbinding_fbo) {
        fDriverBugWorkarounds.flush_queries_before_deleting_or_unbinding_fbo = true;
    }
    if (r.set_wb_ensure_previous_framebuffer_not_deleted) {
        fDriverBugWorkarounds.ensure_previous_framebuffer_not_deleted = true;
    }

    // Copy GrShaderCaps fields
    GrShaderCaps* sc = fShaderCaps.get();
    sc->fGLSLGeneration = static_cast<SkSL::GLSLGeneration>(r.sc_glsl_generation);
    sc->fVersionDeclString =
            get_glsl_version_decl_string(standard, sc->fGLSLGeneration, fIsCoreProfile);
    sc->fAdvBlendEqInteraction =
            static_cast<GrShaderCaps::AdvBlendEqInteraction>(r.sc_adv_blend_eq_interaction);
    sc->fMaxFragmentSamplers = r.sc_max_fragment_samplers;
    sc->fFBFetchColorName = skia_rs_ganesh_gl_core_caps_static_str(r.sc_fb_fetch_color_name_id);
    sc->fFBFetchExtensionString =
            skia_rs_ganesh_gl_core_caps_static_str(r.sc_fb_fetch_extension_str_id);
    sc->fNoPerspectiveInterpolationExtensionString =
            skia_rs_ganesh_gl_core_caps_static_str(r.sc_noperspective_extension_str_id);
    sc->fSampleVariablesExtensionString =
            skia_rs_ganesh_gl_core_caps_static_str(r.sc_sample_variables_extension_str_id);
    sc->fShaderDerivativeExtensionString =
            skia_rs_ganesh_gl_core_caps_static_str(r.sc_shader_derivative_extension_str_id);
    sc->fSecondaryOutputExtensionString =
            skia_rs_ganesh_gl_core_caps_static_str(r.sc_secondary_output_extension_str_id);
    sc->fExternalTextureExtensionString =
            skia_rs_ganesh_gl_core_caps_static_str(r.sc_external_texture_extension_str_id);
    sc->fSecondExternalTextureExtensionString =
            skia_rs_ganesh_gl_core_caps_static_str(r.sc_second_external_texture_extension_str_id);

    sc->fFBFetchNeedsCustomOutput = r.sc_fb_fetch_needs_custom_output;
    sc->fFBFetchSupport = r.sc_fb_fetch_support;
    sc->fUsesPrecisionModifiers = r.sc_uses_precision_modifiers;
    sc->fFlatInterpolationSupport = r.sc_flat_interpolation_support;
    sc->fPreferFlatInterpolation = r.sc_prefer_flat_interpolation;
    sc->fNoPerspectiveInterpolationSupport = r.sc_noperspective_interpolation_support;
    sc->fSampleMaskSupport = r.sc_sample_mask_support;
    sc->fExternalTextureSupport = r.sc_external_texture_support;
    sc->fVertexIDSupport = r.sc_vertex_id_support;
    sc->fInfinitySupport = r.sc_infinity_support;
    sc->fNonconstantArrayIndexSupport = r.sc_nonconstant_array_index_support;
    sc->fBitManipulationSupport = r.sc_bit_manipulation_support;
    sc->fFloatIs32Bits = r.sc_float_is_32_bits;
    sc->fHalfIs32Bits = r.sc_half_is_32_bits;
    sc->fHasLowFragmentPrecision = r.sc_has_low_fragment_precision;
    sc->fBuiltinFMASupport = r.sc_builtin_fma_support;
    sc->fBuiltinDeterminantSupport = r.sc_builtin_determinant_support;
    sc->fDualSourceBlendingSupport = r.sc_dual_source_blending_support;
    sc->fShaderDerivativeSupport = r.sc_shader_derivative_support;
    sc->fExplicitTextureLodSupport = r.sc_explicit_texture_lod_support;
    sc->fIntegerSupport = r.sc_integer_support;
    sc->fNonsquareMatrixSupport = r.sc_nonsquare_matrix_support;
    sc->fInverseHyperbolicSupport = r.sc_inverse_hyperbolic_support;
    sc->fRewriteSwitchStatements = r.sc_rewrite_switch_statements;
    sc->fCanUseVoidInSequenceExpressions = r.sc_can_use_void_in_sequence_expressions;
    sc->fCanUseMinAndAbsTogether = r.sc_can_use_min_and_abs_together;
    sc->fCanUseFractForNegativeValues = r.sc_can_use_fract_for_negative_values;
    sc->fMustForceNegatedAtanParamToFloat = r.sc_must_force_negated_atan_param_to_float;
    sc->fMustForceNegatedLdexpParamToMultiply = r.sc_must_force_negated_ldexp_param_to_multiply;
    sc->fMustDoOpBetweenFloorAndAbs = r.sc_must_do_op_between_floor_and_abs;
    sc->fRequiresLocalOutputColorForFBFetch = r.sc_requires_local_output_color_for_fb_fetch;
    sc->fMustObfuscateUniformColor = r.sc_must_obfuscate_uniform_color;
    sc->fPerlinNoiseRoundingFix = r.sc_perlin_noise_rounding_fix;
    sc->fAvoidDfDxForGradientsWhenPossible = r.sc_avoid_dfdx_for_gradients_when_possible;
    sc->fMustGuardDivisionEvenAfterExplicitZeroCheck =
            r.sc_must_guard_division_even_after_explicit_zero_check;
    sc->fRewriteMatrixComparisons = r.sc_rewrite_matrix_comparisons;
    sc->fCanUseFragCoord = r.sc_can_use_frag_coord;
    sc->fMustWriteToFragColor = r.sc_must_write_to_frag_color;
    sc->fRemoveConstFromFunctionParameters = r.sc_remove_const_from_function_parameters;
    sc->fNoDefaultPrecisionForExternalSamplers = r.sc_no_default_precision_for_external_samplers;

    // Stencil formats
    fStencilFormats.clear();
    for (uint8_t i = 0; i < r.stencil_format_count; ++i) {
        fStencilFormats.push_back(static_cast<GrGLFormat>(r.stencil_formats[i]));
    }

    // Format table & color-type map
    for (int i = 0; i < kGrColorTypeCnt; ++i) {
        fColorTypeToFormatTable[i] = GrGLFormat::kUnknown;
    }
    for (int i = 0; i < kGrColorTypeCnt; ++i) {
        auto fmt = static_cast<GrGLFormat>(r.color_type_to_format[i]);
        if (fmt != GrGLFormat::kUnknown) {
            this->setColorTypeFormat(static_cast<GrColorType>(i), fmt);
        }
    }
    for (int i = 0; i < kGrGLColorFormatCount; ++i) {
        const FfiFormatInfoSpec& src = r.format_table[i];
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
                const FfiColorTypeInfoSpec& sct = src.color_type_infos[j];
                ColorTypeInfo& dct = dst.fColorTypeInfos[j];
                dct.fColorType = static_cast<GrColorType>(sct.color_type);
                dct.fFlags = sct.flags;
                dct.fReadSwizzle = swizzle_from_key(sct.read_swizzle_key);
                dct.fWriteSwizzle = swizzle_from_key(sct.write_swizzle_key);
                dct.fExternalIOFormatCount = sct.external_io_format_count;
                if (sct.external_io_format_count > 0) {
                    dct.fExternalIOFormats =
                            std::make_unique<ColorTypeInfo::ExternalIOFormats[]>(
                                    sct.external_io_format_count);
                    for (int k = 0; k < sct.external_io_format_count; ++k) {
                        const FfiExternalIoFormatSpec& sio = sct.external_io_formats[k];
                        auto& dio = dct.fExternalIOFormats[k];
                        dio.fColorType = static_cast<GrColorType>(sio.color_type);
                        dio.fExternalType = sio.external_type;
                        dio.fExternalTexImageFormat = sio.external_tex_image_format;
                        dio.fExternalReadFormat = sio.external_read_format;
                        dio.fRequiresImplementationReadQuery =
                                sio.requires_implementation_read_query;
                    }
                }
            }
        }
    }

    this->setupSampleCounts(ctxInfo, gli);

    this->finishInitialization(contextOptions);

    fAvoidStencilBuffers = r.avoid_stencil_buffers;
    sc->fDstReadInShaderSupport = sc->fFBFetchSupport;

    SkASSERT(fMSAAResolvesAutomatically ==
             (fMSFBOType == kES_EXT_MsToTexture_MSFBOType ||
              fMSFBOType == kES_IMG_MsToTexture_MSFBOType));
}

// Private helper methods retained for exact symbol parity with GrGLCaps.h
void GrGLCaps::initGLSL(const GrGLContextInfo&, const GrGLInterface*) {}
void GrGLCaps::initFSAASupport(const GrContextOptions&, const GrGLContextInfo&,
                               const GrGLInterface*) {}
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
    GrGLStandard standard = effective_standard(ctxInfo.standard());
    GrGLVersion version = ctxInfo.version();

    int maxSampleCnt = 1;
    if (GrGLCaps::kES_IMG_MsToTexture_MSFBOType == fMSFBOType) {
        GR_GL_GetIntegerv(gli, GR_GL_MAX_SAMPLES_IMG, &maxSampleCnt);
    } else if (GrGLCaps::kNone_MSFBOType != fMSFBOType) {
        GR_GL_GetIntegerv(gli, GR_GL_MAX_SAMPLES, &maxSampleCnt);
    }

    const bool useInternalformatQuery =
            skia_rs_ganesh_gl_core_caps_should_query_internalformat_samples(
                    static_cast<uint32_t>(standard), version, ctx_info_has_ext_cb, &ctxInfo);

#if defined(SK_BUILD_FOR_IOS) && TARGET_OS_SIMULATOR
    constexpr bool kIsIosSim = true;
#else
    constexpr bool kIsIosSim = false;
#endif

    for (int i = 0; i < kGrGLColorFormatCount; ++i) {
        uint32_t flags = fFormatTable[i].fFlags;
        std::vector<int32_t> rawCounts;
        if ((flags & FormatInfo::kFBOColorAttachmentWithMSAA_Flag) && useInternalformatQuery) {
            SkASSERT(FormatInfo::kFBOColorAttachment_Flag & flags);
            SkASSERT(GrGLCaps::kNone_MSFBOType != fMSFBOType);
            int count = 0;
            GrGLFormat grGLFormat = static_cast<GrGLFormat>(i);
            GrGLenum glFormat = this->getRenderbufferInternalFormat(grGLFormat);
            GR_GL_GetInternalformativ(
                    gli, GR_GL_RENDERBUFFER, glFormat, GR_GL_NUM_SAMPLE_COUNTS, 1, &count);
            if (count > 0) {
                rawCounts.resize(count);
                GR_GL_GetInternalformativ(
                        gli, GR_GL_RENDERBUFFER, glFormat, GR_GL_SAMPLES, count, rawCounts.data());
            }
        }
        size_t n = skia_rs_ganesh_gl_core_caps_compute_sample_counts(
                flags,
                useInternalformatQuery,
                static_cast<uint32_t>(fMSFBOType),
                maxSampleCnt,
                kIsIosSim,
                rawCounts.data(),
                rawCounts.size(),
                nullptr,
                0);
        fFormatTable[i].fColorSampleCounts.clear();
        if (n > 0) {
            fFormatTable[i].fColorSampleCounts.resize(static_cast<int>(n));
            skia_rs_ganesh_gl_core_caps_compute_sample_counts(
                    flags,
                    useInternalformatQuery,
                    static_cast<uint32_t>(fMSFBOType),
                    maxSampleCnt,
                    kIsIosSim,
                    rawCounts.data(),
                    rawCounts.size(),
                    fFormatTable[i].fColorSampleCounts.begin(),
                    n);
        }
    }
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
    writer->appendCString("MSAA Type",
                          skia_rs_ganesh_gl_core_caps_enum_name(1, static_cast<uint32_t>(fMSFBOType)));
    writer->appendCString(
            "Invalidate FB Type",
            skia_rs_ganesh_gl_core_caps_enum_name(2, static_cast<uint32_t>(fInvalidateFBType)));
    writer->appendCString(
            "Invalidate Buffer Type",
            skia_rs_ganesh_gl_core_caps_enum_name(3, static_cast<uint32_t>(fInvalidateBufferType)));
    writer->appendCString(
            "Map Buffer Type",
            skia_rs_ganesh_gl_core_caps_enum_name(4, static_cast<uint32_t>(fMapBufferType)));
    writer->appendCString(
            "Multi Draw Type",
            skia_rs_ganesh_gl_core_caps_enum_name(0, static_cast<uint32_t>(fMultiDrawType)));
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

    writer->appendBool(
            "Intermediate texture for partial updates of unorm textures ever bound to FBOs",
            fDisallowTexSubImageForUnormConfigTexturesEverBoundToFBO);
    writer->appendBool("Intermediate texture for all updates of textures bound to FBOs",
                       fUseDrawInsteadOfAllRenderTargetWrites);
    writer->appendBool("Max instances per draw without crashing (or zero)",
                       fMaxInstancesPerDrawWithoutCrashing);

    writer->beginArray("formats");
    for (int i = 0; i < kGrGLColorFormatCount; ++i) {
        writer->beginObject(nullptr, false);
        writer->appendHexU32("flags", fFormatTable[i].fFlags);
        writer->appendHexU32("f_type", (uint32_t)fFormatTable[i].fFormatType);
        writer->appendHexU32("c_internal", fFormatTable[i].fCompressedInternalFormat);
        writer->appendHexU32("i_for_teximage", fFormatTable[i].fInternalFormatForTexImageOrStorage);
        writer->appendHexU32("i_for_renderbuffer", fFormatTable[i].fInternalFormatForRenderbuffer);
        writer->appendHexU32("default_ex_format", fFormatTable[i].fDefaultExternalFormat);
        writer->appendHexU32("default_ex_type", fFormatTable[i].fDefaultExternalType);
        writer->appendHexU32("default_color_type", (uint32_t)fFormatTable[i].fDefaultColorType);

        writer->beginArray("surface color types");
        for (int j = 0; j < fFormatTable[i].fColorTypeInfoCount; ++j) {
            const auto& ctInfo = fFormatTable[i].fColorTypeInfos[j];
            writer->beginObject(nullptr, false);
            writer->appendHexU32("colorType", (uint32_t)ctInfo.fColorType);
            writer->appendHexU32("flags", ctInfo.fFlags);

            writer->beginArray("data color types");
            for (int k = 0; k < ctInfo.fExternalIOFormatCount; ++k) {
                const auto& ioInfo = ctInfo.fExternalIOFormats[k];
                writer->beginObject(nullptr, false);
                writer->appendHexU32("colorType", (uint32_t)ioInfo.fColorType);
                writer->appendHexU32("ex_type", ioInfo.fExternalType);
                writer->appendHexU32("ex_teximage", ioInfo.fExternalTexImageFormat);
                writer->appendHexU32("ex_read", ioInfo.fExternalReadFormat);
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
void GrGLCaps::onDumpJSON(SkJSONWriter* writer) const {}
#endif

void GrGLCaps::getTexImageExternalFormatAndType(GrGLFormat surfaceFormat,
                                                GrGLenum* externalFormat,
                                                GrGLenum* externalType) const {
    const auto& info = this->getFormatInfo(surfaceFormat);
    *externalType = info.fDefaultExternalType;
    *externalFormat = info.fDefaultExternalFormat;
}

void GrGLCaps::getTexSubImageDefaultFormatTypeAndColorType(GrGLFormat format,
                                                           GrGLenum* externalFormat,
                                                           GrGLenum* externalType,
                                                           GrColorType* colorType) const {
    const auto& info = this->getFormatInfo(format);
    *externalType = info.fDefaultExternalType;
    *externalFormat = info.fDefaultExternalFormat;
    *colorType = info.fDefaultColorType;
}

void GrGLCaps::getTexSubImageExternalFormatAndType(GrGLFormat surfaceFormat,
                                                   GrColorType surfaceColorType,
                                                   GrColorType memoryColorType,
                                                   GrGLenum* externalFormat,
                                                   GrGLenum* externalType) const {
    this->getExternalFormat(surfaceFormat,
                            surfaceColorType,
                            memoryColorType,
                            kTexImage_ExternalFormatUsage,
                            externalFormat,
                            externalType);
}

void GrGLCaps::getReadPixelsFormat(GrGLFormat surfaceFormat,
                                   GrColorType surfaceColorType,
                                   GrColorType memoryColorType,
                                   GrGLenum* externalFormat,
                                   GrGLenum* externalType) const {
    this->getExternalFormat(surfaceFormat,
                            surfaceColorType,
                            memoryColorType,
                            kReadPixels_ExternalFormatUsage,
                            externalFormat,
                            externalType);
}

void GrGLCaps::getExternalFormat(GrGLFormat surfaceFormat,
                                 GrColorType surfaceColorType,
                                 GrColorType memoryColorType,
                                 ExternalFormatUsage usage,
                                 GrGLenum* externalFormat,
                                 GrGLenum* externalType) const {
    SkASSERT(externalFormat && externalType);
    *externalFormat = this->getFormatInfo(surfaceFormat)
                              .externalFormat(surfaceColorType, memoryColorType, usage);
    *externalType =
            this->getFormatInfo(surfaceFormat).externalType(surfaceColorType, memoryColorType);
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

bool GrGLCaps::canCopyTexSubImage(GrGLFormat dstFormat,
                                  bool dstHasMSAARenderBuffer,
                                  const GrTextureType* dstTypeIfTexture,
                                  GrGLFormat srcFormat,
                                  bool srcHasMSAARenderBuffer,
                                  const GrTextureType* srcTypeIfTexture) const {
    return skia_rs_ganesh_gl_core_caps_can_copy_tex_sub_image(
            static_cast<uint32_t>(effective_standard(fStandard)),
            fAllowBGRA8CopyTexSubImage,
            fAllowSRGBCopyTexSubImage,
            static_cast<uint32_t>(dstFormat),
            this->getFormatDefaultExternalType(dstFormat),
            dstHasMSAARenderBuffer,
            dstTypeIfTexture ? static_cast<int32_t>(*dstTypeIfTexture) : -1,
            static_cast<uint32_t>(srcFormat),
            this->getFormatDefaultExternalType(srcFormat),
            srcHasMSAARenderBuffer,
            srcTypeIfTexture ? static_cast<int32_t>(*srcTypeIfTexture) : -1,
            this->canFormatBeFBOColorAttachment(srcFormat));
}

bool GrGLCaps::canCopyAsBlit(GrGLFormat dstFormat,
                             int dstSampleCnt,
                             const GrTextureType* dstTypeIfTexture,
                             GrGLFormat srcFormat,
                             int srcSampleCnt,
                             const GrTextureType* srcTypeIfTexture,
                             const SkRect& srcBounds,
                             bool srcBoundsExact,
                             const SkIRect& srcRect,
                             const SkIRect& dstRect) const {
    return skia_rs_ganesh_gl_core_caps_can_copy_as_blit(
            fBlitFramebufferFlags,
            this->useDrawInsteadOfAllRenderTargetWrites(),
            static_cast<uint32_t>(dstFormat),
            this->canFormatBeFBOColorAttachment(dstFormat),
            dstSampleCnt,
            dstTypeIfTexture ? static_cast<int32_t>(*dstTypeIfTexture) : -1,
            static_cast<uint32_t>(srcFormat),
            this->canFormatBeFBOColorAttachment(srcFormat),
            srcSampleCnt,
            srcTypeIfTexture ? static_cast<int32_t>(*srcTypeIfTexture) : -1,
            srcBounds.fLeft,
            srcBounds.fTop,
            srcBounds.fRight,
            srcBounds.fBottom,
            srcBoundsExact,
            srcRect.fLeft,
            srcRect.fTop,
            srcRect.fRight,
            srcRect.fBottom,
            dstRect.fLeft,
            dstRect.fTop,
            dstRect.fRight,
            dstRect.fBottom);
}

bool GrGLCaps::canCopyAsDraw(GrGLFormat dstFormat, bool srcIsTexturable, bool scalingCopy) const {
    return skia_rs_ganesh_gl_core_caps_can_copy_as_draw(
            this->isFormatRenderable(dstFormat, 1),
            srcIsTexturable,
            fDisableScalingCopyAsDraws,
            scalingCopy);
}

bool GrGLCaps::onCanCopySurface(const GrSurfaceProxy* dst,
                                const SkIRect& dstRect,
                                const GrSurfaceProxy* src,
                                const SkIRect& srcRect) const {
    if (src->isProtected() == GrProtected::kYes && dst->isProtected() != GrProtected::kYes) {
        return false;
    }

    int dstSampleCnt = 0;
    int srcSampleCnt = 0;
    if (const GrRenderTargetProxy* rtProxy = dst->asRenderTargetProxy()) {
        dstSampleCnt = rtProxy->numSamples();
    }
    if (const GrRenderTargetProxy* rtProxy = src->asRenderTargetProxy()) {
        srcSampleCnt = rtProxy->numSamples();
    }
    SkASSERT((dstSampleCnt > 0) == SkToBool(dst->asRenderTargetProxy()));
    SkASSERT((srcSampleCnt > 0) == SkToBool(src->asRenderTargetProxy()));

    const GrTextureProxy* dstTex = dst->asTextureProxy();
    const GrTextureProxy* srcTex = src->asTextureProxy();

    GrTextureType dstTexType;
    GrTextureType* dstTexTypePtr = nullptr;
    GrTextureType srcTexType;
    GrTextureType* srcTexTypePtr = nullptr;
    if (dstTex) {
        dstTexType = dstTex->textureType();
        dstTexTypePtr = &dstTexType;
    }
    if (srcTex) {
        srcTexType = srcTex->textureType();
        srcTexTypePtr = &srcTexType;
    }

    auto dstFormat = GrBackendFormats::AsGLFormat(dst->backendFormat());
    auto srcFormat = GrBackendFormats::AsGLFormat(src->backendFormat());
    const bool scalingCopy = srcRect.size() != dstRect.size();
    if (!scalingCopy &&
        this->canCopyTexSubImage(dstFormat,
                                 has_msaa_render_buffer(dst, *this),
                                 dstTexTypePtr,
                                 srcFormat,
                                 has_msaa_render_buffer(src, *this),
                                 srcTexTypePtr)) {
        return true;
    }
    return this->canCopyAsBlit(dstFormat,
                               dstSampleCnt,
                               dstTexTypePtr,
                               srcFormat,
                               srcSampleCnt,
                               srcTexTypePtr,
                               src->getBoundsRect(),
                               src->priv().isExact(),
                               srcRect,
                               dstRect) ||
           this->canCopyAsDraw(dstFormat, SkToBool(srcTex), scalingCopy);
}

GrCaps::DstCopyRestrictions GrGLCaps::getDstCopyRestrictions(const GrRenderTargetProxy* src,
                                                             GrColorType colorType) const {
    const auto* texProxy = src->asTextureProxy();
    auto srcFormat = GrBackendFormats::AsGLFormat(src->backendFormat());
    FfiDstCopyRestrictionsResult res = skia_rs_ganesh_gl_core_caps_get_dst_copy_restrictions(
            texProxy != nullptr,
            this->isFormatAsColorTypeRenderable(colorType, src->backendFormat()),
            static_cast<uint32_t>(texProxy ? texProxy->textureType() : GrTextureType::kNone),
            src->numSamples(),
            static_cast<uint32_t>(srcFormat),
            this->canFormatBeFBOColorAttachment(srcFormat),
            this->usesMSAARenderBuffers(),
            fBlitFramebufferFlags);
    DstCopyRestrictions out = {};
    if (res.rects_must_match) {
        out.fRectsMustMatch = GrSurfaceProxy::RectsMustMatch::kYes;
    }
    out.fMustCopyWholeSrc = res.must_copy_whole_src;
    return out;
}

void GrGLCaps::onApplyOptionsOverrides(const GrContextOptions& options) {
    if (options.fDisableDriverCorrectnessWorkarounds) {
        SkASSERT(!fDoManualMipmapping);
        SkASSERT(!fClearToBoundaryValuesIsBroken);
        SkASSERT(0 == fMaxInstancesPerDrawWithoutCrashing);
        SkASSERT(!fDrawArraysBaseVertexIsBroken);
        SkASSERT(!fDisallowTexSubImageForUnormConfigTexturesEverBoundToFBO);
        SkASSERT(!fUseDrawInsteadOfAllRenderTargetWrites);
        SkASSERT(!fRequiresCullFaceEnableDisableWhenDrawingLinesAfterNonLines);
        SkASSERT(!fDontSetBaseOrMaxLevelForExternalTextures);
        SkASSERT(!fNeverDisableColorWrites);
    }
    bool progBin = fProgramBinarySupport;
    bool skipErr = fSkipErrorChecks;
    skia_rs_ganesh_gl_core_caps_apply_options_overrides(
            static_cast<uint32_t>(options.fShaderCacheStrategy),
            static_cast<uint32_t>(options.fSkipGLErrorChecks),
            &progBin,
            &skipErr);
    fProgramBinarySupport = progBin;
    fSkipErrorChecks = skipErr;
}

bool GrGLCaps::onSurfaceSupportsWritePixels(const GrSurface* surface) const {
    auto tex = static_cast<const GrGLTexture*>(surface->asTexture());
    auto rt = surface->asRenderTarget();
    return skia_rs_ganesh_gl_core_caps_surface_supports_write_pixels(
            fDisallowTexSubImageForUnormConfigTexturesEverBoundToFBO,
            fUseDrawInsteadOfAllRenderTargetWrites,
            this->usesMSAARenderBuffers(),
            tex != nullptr,
            tex ? tex->hasBaseLevelBeenBoundToFBO() : false,
            rt != nullptr,
            rt ? rt->numSamples() : 0);
}

GrCaps::SurfaceReadPixelsSupport GrGLCaps::surfaceSupportsReadPixels(
        const GrSurface* surface) const {
    auto tex = static_cast<const GrGLTexture*>(surface->asTexture());
    auto rt = static_cast<const GrGLRenderTarget*>(surface->asRenderTarget());
    uint32_t res = skia_rs_ganesh_gl_core_caps_surface_supports_read_pixels(
            surface->isProtected(),
            tex != nullptr,
            tex ? tex->target() : 0,
            tex ? static_cast<uint32_t>(tex->format()) : 0,
            rt != nullptr,
            rt ? rt->numSamples() : 0,
            rt ? (rt->asTexture() != nullptr) : false);
    return static_cast<SurfaceReadPixelsSupport>(res);
}

GrCaps::SupportedRead GrGLCaps::onSupportedReadPixelsColorType(
        GrColorType srcColorType,
        const GrBackendFormat& srcBackendFormat,
        GrColorType dstColorType) const {
    SkTextureCompressionType compression = GrBackendFormatToCompressionType(srcBackendFormat);
    if (compression != SkTextureCompressionType::kNone) {
        return {static_cast<GrColorType>(
                        skia_rs_ganesh_gl_core_caps_compressed_read_pixels_color_type(
                                static_cast<uint32_t>(compression))),
                0};
    }

    const auto& formatInfo = this->getFormatInfo(GrBackendFormats::AsGLFormat(srcBackendFormat));
    for (int i = 0; i < formatInfo.fColorTypeInfoCount; ++i) {
        if (formatInfo.fColorTypeInfos[i].fColorType == srcColorType) {
            const ColorTypeInfo& ctInfo = formatInfo.fColorTypeInfos[i];
            std::vector<FfiExternalIoEntry> entries(ctInfo.fExternalIOFormatCount);
            for (int j = 0; j < ctInfo.fExternalIOFormatCount; ++j) {
                const auto& io = ctInfo.fExternalIOFormats[j];
                entries[j] = {static_cast<uint32_t>(io.fColorType),
                              io.fExternalType,
                              io.fExternalTexImageFormat,
                              io.fExternalReadFormat,
                              io.fRequiresImplementationReadQuery};
            }
            FfiSupportedReadWriteResult r =
                    skia_rs_ganesh_gl_core_caps_resolve_supported_read_pixels(
                            formatInfo.fFlags,
                            formatInfo.fHaveQueriedImplementationReadSupport,
                            fPadRG88TransferAlignment,
                            static_cast<uint32_t>(dstColorType),
                            entries.data(),
                            entries.size());
            return {static_cast<GrColorType>(r.color_type),
                    r.offset_alignment_for_transfer_buffer};
        }
    }
    return {GrColorType::kUnknown, 0};
}

GrCaps::SupportedWrite GrGLCaps::supportedWritePixelsColorType(GrColorType surfaceColorType,
                                                               const GrBackendFormat& surfaceFormat,
                                                               GrColorType srcColorType) const {
    const auto& formatInfo = this->getFormatInfo(GrBackendFormats::AsGLFormat(surfaceFormat));
    for (int i = 0; i < formatInfo.fColorTypeInfoCount; ++i) {
        if (formatInfo.fColorTypeInfos[i].fColorType == surfaceColorType) {
            const ColorTypeInfo& ctInfo = formatInfo.fColorTypeInfos[i];
            std::vector<FfiExternalIoEntry> entries(ctInfo.fExternalIOFormatCount);
            for (int j = 0; j < ctInfo.fExternalIOFormatCount; ++j) {
                const auto& io = ctInfo.fExternalIOFormats[j];
                entries[j] = {static_cast<uint32_t>(io.fColorType),
                              io.fExternalType,
                              io.fExternalTexImageFormat,
                              io.fExternalReadFormat,
                              io.fRequiresImplementationReadQuery};
            }
            FfiSupportedReadWriteResult r =
                    skia_rs_ganesh_gl_core_caps_resolve_supported_write_pixels(
                            formatInfo.fFlags,
                            static_cast<uint32_t>(srcColorType),
                            entries.data(),
                            entries.size());
            return {static_cast<GrColorType>(r.color_type),
                    r.offset_alignment_for_transfer_buffer};
        }
    }
    size_t align = (formatInfo.fFlags & FormatInfo::kTransfers_Flag) ? 1 : 0;
    return {GrColorType::kUnknown, align};
}

bool GrGLCaps::programBinaryFormatIsValid(GrGLenum binaryFormat) const {
    return std::find(fProgramBinaryFormats.begin(), fProgramBinaryFormats.end(), binaryFormat) !=
           fProgramBinaryFormats.end();
}

bool GrGLCaps::onIsWindowRectanglesSupportedForRT(const GrBackendRenderTarget& backendRT) const {
    GrGLFramebufferInfo fbInfo;
    SkAssertResult(GrBackendRenderTargets::GetGLFramebufferInfo(backendRT, &fbInfo));
    return fbInfo.fFBOID != 0;
}

bool GrGLCaps::isFormatSRGB(const GrBackendFormat& format) const {
    return GrBackendFormats::AsGLFormat(format) == GrGLFormat::kSRGB8_ALPHA8;
}

bool GrGLCaps::isFormatTexturable(const GrBackendFormat& format, GrTextureType textureType) const {
    if (textureType == GrTextureType::kRectangle && !this->rectangleTextureSupport()) {
        return false;
    }
    return this->isFormatTexturable(GrBackendFormats::AsGLFormat(format));
}

bool GrGLCaps::isFormatTexturable(GrGLFormat format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return SkToBool(info.fFlags & FormatInfo::kTexturable_Flag);
}

bool GrGLCaps::isFormatAsColorTypeRenderable(GrColorType ct,
                                             const GrBackendFormat& format,
                                             int sampleCount) const {
    if (format.textureType() == GrTextureType::kRectangle && !this->rectangleTextureSupport()) {
        return false;
    }
    if (format.textureType() == GrTextureType::kExternal) {
        return false;
    }
    auto f = GrBackendFormats::AsGLFormat(format);
    const FormatInfo& info = this->getFormatInfo(f);
    if (!SkToBool(info.colorTypeFlags(ct) & ColorTypeInfo::kRenderable_Flag)) {
        return false;
    }
    return this->isFormatRenderable(f, sampleCount);
}

bool GrGLCaps::isFormatRenderable(const GrBackendFormat& format, int sampleCount) const {
    if (format.textureType() == GrTextureType::kRectangle && !this->rectangleTextureSupport()) {
        return false;
    }
    if (format.textureType() == GrTextureType::kExternal) {
        return false;
    }
    return this->isFormatRenderable(GrBackendFormats::AsGLFormat(format), sampleCount);
}

int GrGLCaps::getRenderTargetSampleCount(int requestedCount, GrGLFormat format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return skia_rs_ganesh_gl_core_caps_get_rt_sample_count(
            requestedCount,
            info.fColorSampleCounts.begin(),
            static_cast<size_t>(info.fColorSampleCounts.size()),
            fDriverBugWorkarounds.max_msaa_sample_count_4);
}

int GrGLCaps::maxRenderTargetSampleCount(GrGLFormat format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return skia_rs_ganesh_gl_core_caps_max_rt_sample_count(
            info.fColorSampleCounts.begin(),
            static_cast<size_t>(info.fColorSampleCounts.size()),
            fDriverBugWorkarounds.max_msaa_sample_count_4);
}

bool GrGLCaps::canFormatBeFBOColorAttachment(GrGLFormat format) const {
    return SkToBool(this->getFormatInfo(format).fFlags & FormatInfo::kFBOColorAttachment_Flag);
}

bool GrGLCaps::isFormatCopyable(const GrBackendFormat& format) const {
    return this->canFormatBeFBOColorAttachment(GrBackendFormats::AsGLFormat(format));
}

bool GrGLCaps::formatSupportsTexStorage(GrGLFormat format) const {
    return SkToBool(this->getFormatInfo(format).fFlags & FormatInfo::kUseTexStorage_Flag);
}

bool GrGLCaps::shouldQueryImplementationReadSupport(GrGLFormat format) const {
    const auto& formatInfo = const_cast<GrGLCaps*>(this)->getFormatInfo(format);
    if (!formatInfo.fHaveQueriedImplementationReadSupport) {
        bool needQuery = false;
        for (int i = 0; i < formatInfo.fColorTypeInfoCount && !needQuery; ++i) {
            const auto& surfCTInfo = formatInfo.fColorTypeInfos[i];
            for (int j = 0; j < surfCTInfo.fExternalIOFormatCount; ++j) {
                if (surfCTInfo.fExternalIOFormats[j].fRequiresImplementationReadQuery) {
                    needQuery = true;
                    break;
                }
            }
        }
        if (!needQuery) {
            const_cast<FormatInfo&>(formatInfo).fHaveQueriedImplementationReadSupport = true;
        }
    }
    return !formatInfo.fHaveQueriedImplementationReadSupport;
}

void GrGLCaps::didQueryImplementationReadSupport(GrGLFormat format,
                                                 GrGLenum readFormat,
                                                 GrGLenum readType) const {
    auto& formatInfo = const_cast<GrGLCaps*>(this)->getFormatInfo(format);
    for (int i = 0; i < formatInfo.fColorTypeInfoCount; ++i) {
        auto& surfCTInfo = formatInfo.fColorTypeInfos[i];
        for (int j = 0; j < surfCTInfo.fExternalIOFormatCount; ++j) {
            auto& readCTInfo = surfCTInfo.fExternalIOFormats[j];
            if (readCTInfo.fRequiresImplementationReadQuery) {
                if (readCTInfo.fExternalReadFormat != readFormat ||
                    readCTInfo.fExternalType != readType) {
                    readCTInfo.fExternalReadFormat = 0;
                }
            }
        }
    }
    formatInfo.fHaveQueriedImplementationReadSupport = true;
}

bool GrGLCaps::onAreColorTypeAndFormatCompatible(GrColorType ct,
                                                 const GrBackendFormat& format) const {
    if (format.textureType() == GrTextureType::kExternal) {
        return true;
    }
    GrGLFormat glFormat = GrBackendFormats::AsGLFormat(format);
    const auto& info = this->getFormatInfo(glFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == ct) {
            return true;
        }
    }
    return false;
}

GrBackendFormat GrGLCaps::onGetDefaultBackendFormat(GrColorType ct) const {
    auto format = this->getFormatFromColorType(ct);
    if (format == GrGLFormat::kUnknown) {
        return {};
    }
    return GrBackendFormats::MakeGL(GrGLFormatToEnum(format), GR_GL_TEXTURE_2D);
}

GrBackendFormat GrGLCaps::getBackendFormatFromCompressionType(
        SkTextureCompressionType compressionType) const {
    GrGLenum glEnum = skia_rs_ganesh_gl_core_caps_gl_enum_from_compression_type(
            static_cast<uint32_t>(compressionType),
            this->isFormatTexturable(GrGLFormat::kCOMPRESSED_RGB8_ETC2),
            this->isFormatTexturable(GrGLFormat::kCOMPRESSED_ETC1_RGB8),
            this->isFormatTexturable(GrGLFormat::kCOMPRESSED_RGB8_BC1),
            this->isFormatTexturable(GrGLFormat::kCOMPRESSED_RGBA8_BC1));
    if (glEnum == 0) {
        return {};
    }
    return GrBackendFormats::MakeGL(glEnum, GR_GL_TEXTURE_2D);
}

skgpu::Swizzle GrGLCaps::onGetReadSwizzle(const GrBackendFormat& format,
                                          GrColorType colorType) const {
    GrGLFormat glFormat = GrBackendFormats::AsGLFormat(format);
    const auto& info = this->getFormatInfo(glFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        const auto& ctInfo = info.fColorTypeInfos[i];
        if (ctInfo.fColorType == colorType) {
            return ctInfo.fReadSwizzle;
        }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.",
                 (int)colorType,
                 (int)glFormat);
    return {};
}

skgpu::Swizzle GrGLCaps::getWriteSwizzle(const GrBackendFormat& format,
                                         GrColorType colorType) const {
    const auto& info = this->getFormatInfo(GrBackendFormats::AsGLFormat(format));
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        const auto& ctInfo = info.fColorTypeInfos[i];
        if (ctInfo.fColorType == colorType) {
            return ctInfo.fWriteSwizzle;
        }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.",
                 (int)colorType,
                 (int)GrBackendFormats::AsGLFormat(format));
    return {};
}

GrDstSampleFlags GrGLCaps::onGetDstSampleFlagsForProxy(const GrRenderTargetProxy* rt) const {
    return static_cast<GrDstSampleFlags>(
            skia_rs_ganesh_gl_core_caps_dst_sample_flags_for_proxy(rt->asTextureProxy() != nullptr));
}

bool GrGLCaps::onSupportsDynamicMSAA(const GrRenderTargetProxy* rtProxy) const {
    return !fDisallowDynamicMSAA;
}

size_t GrGLCaps::maxStencilBytesPerBlock() const {
    std::vector<uint32_t> fmts(fStencilFormats.size());
    for (int i = 0; i < fStencilFormats.size(); ++i) {
        fmts[i] = static_cast<uint32_t>(fStencilFormats[i]);
    }
    return skia_rs_ganesh_gl_core_caps_max_stencil_bytes_per_block(fmts.data(), fmts.size());
}

uint64_t GrGLCaps::computeFormatKey(const GrBackendFormat& format) const {
    auto glFormat = GrBackendFormats::AsGLFormat(format);
    return static_cast<uint64_t>(glFormat);
}

GrProgramDesc GrGLCaps::makeDesc(GrRenderTarget* /* rt */,
                                 const GrProgramInfo& programInfo,
                                 ProgramDescOverrideFlags overrideFlags) const {
    SkASSERT(overrideFlags == ProgramDescOverrideFlags::kNone);
    GrProgramDesc desc;
    GrProgramDesc::Build(&desc, programInfo, *this);
    return desc;
}

#if defined(GPU_TEST_UTILS)
std::vector<GrTest::TestFormatColorTypeCombination> GrGLCaps::getTestingCombinations() const {
    GrGLStandard std_eff = effective_standard(fStandard);
    size_t count = skia_rs_ganesh_gl_core_caps_get_testing_combinations(
            static_cast<uint32_t>(std_eff), this->rectangleTextureSupport(), nullptr, 0);
    std::vector<FfiTestingCombination> raw(count);
    skia_rs_ganesh_gl_core_caps_get_testing_combinations(
            static_cast<uint32_t>(std_eff), this->rectangleTextureSupport(), raw.data(), count);
    std::vector<GrTest::TestFormatColorTypeCombination> combos;
    combos.reserve(count);
    for (const auto& c : raw) {
        combos.push_back({static_cast<GrColorType>(c.color_type),
                          GrBackendFormats::MakeGL(c.gl_format_enum, c.gl_target_enum)});
    }
    return combos;
}
#endif
