/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.5 C++/Rust FFI bridge (Part 2 of 3):
// Replaces 10 C++ files under `src/gpu/ganesh/`:
//   GrCaps.cpp, GrDataUtils.cpp, GrDistanceFieldGenFromVector.cpp,
//   GrDriverBugWorkarounds.cpp, GrShaderCaps.cpp, GrShaderVar.cpp,
//   GrStencilSettings.cpp, GrStyle.cpp, GrTestUtils.cpp, SkGr.cpp

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPixelRef.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDriverBugWorkarounds.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkIDChangeListener.h"
#include "include/private/SkMacros.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTPin.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "modules/skcms/skcms.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkDistanceFieldGen.h"
#include "src/core/SkMessageBus.h"
#include "src/core/SkPaintPriv.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRandom.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/DitherUtils.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColorInfo.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDistanceFieldGenFromVector.h"
#include "src/gpu/ganesh/GrFPArgs.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrFragmentProcessors.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrPixmap.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrWindowRectangles.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrSkSLFP.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/image/GrMippedBitmap.h"
#include "src/shaders/SkShaderBase.h"
#include "src/utils/SkDashPathPriv.h"

#ifdef SK_ENABLE_DUMP_GPU
#include "src/utils/SkJSONWriter.h"
#endif

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

using BytesOutCb = void (*)(const uint8_t*, size_t, void*);
using EvalTfCb = float (*)(const skcms_TransferFunction*, float);
using JsonBoolCb = void (*)(const char*, size_t, bool, void*);
using JsonS32Cb = void (*)(const char*, size_t, int32_t, void*);
using JsonHexU32Cb = void (*)(const char*, size_t, uint32_t, void*);
using JsonStrCb = void (*)(const char*, size_t, const char*, size_t, void*);
using ContainsFallbackCb = bool (*)(float, float, void*);
using DashIntervalsCb = void (*)(const float*, size_t, float, void*);

struct FfiShaderCapsOptions {
    bool disable_driver_correctness_workarounds;
    bool reduced_shader_variations;
    bool suppress_dual_source_blending;
    bool suppress_framebuffer_fetch;
};

struct FfiShaderCapsState {
    bool shader_derivative_support;
    bool dst_read_in_shader_support;
    bool dual_source_blending_support;
    bool integer_support;
    bool nonsquare_matrix_support;
    bool inverse_hyperbolic_support;
    bool fb_fetch_support;
    bool uses_precision_modifiers;
    bool can_use_void_in_sequence_expressions;
    bool can_use_min_and_abs_together;
    bool can_use_fract_for_negative_values;
    bool must_force_negated_atan_param_to_float;
    bool must_force_negated_ldexp_param_to_multiply;
    bool atan2_implemented_as_atan_y_over_x;
    bool must_do_op_between_floor_and_abs;
    bool requires_local_output_color_for_fb_fetch;
    bool must_obfuscate_uniform_color;
    bool must_guard_division_even_after_explicit_zero_check;
    bool can_use_frag_coord;
    bool rewrite_switch_statements;
    bool must_write_to_frag_color;
    bool no_default_precision_for_external_samplers;
    bool rewrite_matrix_vector_multiply;
    bool rewrite_matrix_comparisons;
    bool perlin_noise_rounding_fix;
    bool must_declare_fragment_front_facing;
    bool cannot_use_relaxed_precision_on_image_sample;
    bool flat_interpolation_support;
    bool prefer_flat_interpolation;
    bool no_perspective_interpolation_support;
    bool sample_mask_support;
    bool external_texture_support;
    bool vertex_id_support;
    bool infinity_support;
    bool nonconstant_array_index_support;
    bool bit_manipulation_support;
    bool float_is_32_bits;
    bool half_is_32_bits;
    bool has_low_fragment_precision;
    bool builtin_fma_support;
    bool builtin_determinant_support;
    bool reduced_shader_mode;
    int32_t max_fragment_samplers;
    uint32_t adv_blend_eq_interaction;
};

struct FfiCapsApplyOptions {
    bool disable_driver_correctness_workarounds;
    uint32_t use_draw_instead_of_clear;
    int32_t max_texture_size_override;
    bool suppress_advanced_blend_equations;
    bool clear_all_textures;
    bool disallow_write_and_transfer_pixel_row_bytes;
    bool suppress_mipmap_support;
    int32_t internal_multisample_count;
    bool avoid_stencil_buffers;
    bool disable_tessellation_path_renderer;
    uint32_t driver_bug_workarounds_mask;
};

struct FfiCapsOverrideState {
    bool native_draw_indirect_support;
    bool use_client_side_indirect_buffers;
    bool disable_tessellation_path_renderer;
    bool avoid_stencil_buffers;
    bool avoid_write_pixels_fast_path;
    bool native_draw_indexed_indirect_is_broken;
    uint32_t adv_blend_eq_disable_flags;
    bool perform_color_clears_as_draws;
    bool perform_stencil_clears_as_draws;
    int32_t max_texture_size;
    int32_t max_render_target_size;
    int32_t max_preferred_render_target_size;
    uint32_t blend_equation_support;
    bool should_initialize_textures;
    bool write_pixels_row_bytes_support;
    bool transfer_pixels_to_row_bytes_support;
    bool mipmap_support;
    int32_t max_window_rectangles;
    int32_t internal_multisample_count;
    uint32_t driver_bug_workarounds_mask;
};

struct FfiCapsOverrideResult {
    bool workarounds_assert_ok;
    bool capped_window_rectangles;
    int32_t original_window_rectangles;
};

struct FfiCapsDumpState {
    bool npot_texture_tile_support;
    bool mipmap_support;
    bool aniso_support;
    bool reuse_scratch_textures;
    bool reuse_scratch_buffers;
    bool gpu_tracing_support;
    bool oversized_stencil_support;
    bool texture_barrier_support;
    bool sample_locations_support;
    bool draw_instanced_support;
    bool native_draw_indirect_support;
    bool use_client_side_indirect_buffers;
    bool conservative_raster_support;
    bool wireframe_support;
    bool msaa_resolves_automatically;
    bool use_primitive_restart;
    bool prefer_client_side_dynamic_buffers;
    bool prefer_fullscreen_clears;
    bool discard_stencil_values_after_render_pass;
    bool clears_are_faster_than_loads;
    bool two_sided_stencil_refs_and_masks_must_match;
    bool must_clear_uploaded_buffer_data;
    bool should_initialize_textures;
    bool buffers_are_initially_zero;
    bool supports_ahardware_buffer_images;
    bool semaphore_support;
    bool backend_semaphore_support;
    bool finished_proc_async_callback_support;
    bool cross_context_texture_support;
    bool half_float_vertex_attribute_support;
    bool dynamic_state_array_geometry_processor_texture_support;
    bool supports_protected_content;
    bool perform_partial_clears_as_draws;
    bool perform_color_clears_as_draws;
    bool avoid_large_index_buffer_draws;
    bool perform_stencil_clears_as_draws;
    bool transfer_from_buffer_to_texture_support;
    bool transfer_from_surface_to_buffer_support;
    bool write_pixels_row_bytes_support;
    bool transfer_pixels_to_row_bytes_support;
    bool read_pixels_row_bytes_support;
    bool disable_tessellation_path_renderer;
    bool clamp_to_border_support;
    bool prefer_vram_use_over_flushes;
    bool avoid_stencil_buffers;
    bool avoid_write_pixels_fast_path;
    bool native_draw_indexed_indirect_is_broken;
    bool avoid_reordering_render_tasks;
    bool avoid_dithering;
    bool disable_perspective_sdf_text;
    uint32_t adv_blend_eq_disable_flags;
    int32_t max_vertex_attributes;
    int32_t max_texture_size;
    int32_t max_render_target_size;
    int32_t max_preferred_render_target_size;
    int32_t max_window_rectangles;
    int32_t internal_multisample_count;
    uint32_t blend_equation_support;
    uint32_t map_buffer_flags;
};

struct FfiConvertPixelsPlan {
    uint32_t kind;
    size_t tight_row_bytes;
    bool flip_y;
    uint32_t load_op;
    uint32_t store_op;
    uint16_t load_swizzle_key;
    uint16_t store_swizzle_key;
    uint16_t combined_swizzle_key;
    bool src_is_srgb;
    bool dst_is_srgb;
    bool alpha_or_cs_conversion;
    bool has_conversion;
    uint32_t lum_mode;
};

struct FfiStorePlan {
    uint32_t store_op;
    uint16_t swizzle_key;
    uint32_t lum_mode;
    bool is_normalized;
    bool is_srgb;
};

struct FfiPathEdge {
    uint32_t kind;
    float pts[8];
    float weight;
};

struct FfiStyleKeyParams {
    bool is_dashed;
    bool has_path_effect;
    bool has_non_dash_path_effect;
    float dash_phase;
    const float* dash_intervals;
    size_t dash_interval_count;
    bool stroke_need_to_apply;
    uint32_t stroke_style;
    uint32_t stroke_cap;
    uint32_t stroke_join;
    float stroke_miter;
    float stroke_width;
};

struct FfiSkRandomState {
    uint32_t k;
    uint32_t j;
};

struct FfiRandomStrokeRec {
    int32_t init_style;
    float stroke_width;
    bool stroke_and_fill;
    uint32_t cap;
    uint32_t join;
    float miter_limit;
};

extern "C" {

int32_t skia_rs_ganesh_core_workarounds_from_ids(const int32_t* ids, size_t count, uint32_t* out);
uint32_t skia_rs_ganesh_core_workarounds_apply_overrides(uint32_t dst_mask, uint32_t src_mask);

bool skia_rs_ganesh_core_shader_caps_apply_overrides(
        FfiShaderCapsState* state, const FfiShaderCapsOptions* opts, bool gpu_test_utils);
void skia_rs_ganesh_core_shader_caps_dump_json(
        const FfiShaderCapsState* state, JsonBoolCb cb_bool, JsonS32Cb cb_s32,
        JsonStrCb cb_str, void* ctx);

void skia_rs_ganesh_core_caps_prepare_indirect_buffers(FfiCapsOverrideState* state);
FfiCapsOverrideResult skia_rs_ganesh_core_caps_apply_overrides(
        FfiCapsOverrideState* state, const FfiCapsApplyOptions* opts, bool gpu_test_utils);
void skia_rs_ganesh_core_caps_clamp_rt_sizes(FfiCapsOverrideState* state);
void skia_rs_ganesh_core_caps_dump_json(
        const FfiCapsDumpState* state, JsonBoolCb cb_bool, JsonS32Cb cb_s32,
        JsonHexU32Cb cb_hex_u32, JsonStrCb cb_str, void* ctx);
bool skia_rs_ganesh_core_caps_image_footprint_fits_32(
        int32_t w, int32_t h, size_t format_bpb, size_t stencil_bpp, int32_t sample_cnt);
int32_t skia_rs_ganesh_core_caps_adjust_rt_sample_count(
        int32_t count, bool enforce_32, int32_t w, int32_t h, size_t format_bpb, size_t stencil_bpp);
bool skia_rs_ganesh_core_caps_validate_surface_params(
        int32_t w, int32_t h, uint32_t texture_type, bool is_texturable,
        bool mipped, bool mipmap_support, bool renderable, int32_t sample_cnt,
        bool is_renderable, int32_t max_rt_size, int32_t rt_sample_cnt_for_dims,
        int32_t max_tex_size);
size_t skia_rs_ganesh_core_caps_adjust_read_alignment(uint32_t color_type, size_t alignment);
int32_t skia_rs_ganesh_core_caps_ct_format_compat_precheck(uint32_t gr_ct, uint32_t compression);
bool skia_rs_ganesh_core_caps_read_swizzle_precheck(
        uint32_t color_type, uint32_t compression, bool* out_valid, uint16_t* out_swizzle_key);
bool skia_rs_ganesh_core_caps_can_copy_surface_precheck(
        bool dst_ro, bool fmts_eq,
        int32_t dw, int32_t dh, int32_t dl, int32_t dt, int32_t dr, int32_t db,
        int32_t sw, int32_t sh, int32_t sl, int32_t st, int32_t sr, int32_t sb);
uint32_t skia_rs_ganesh_core_caps_color_type_fallback(uint32_t ct);
bool skia_rs_ganesh_core_caps_can_query_dst_sample_flags(
        bool texture_barrier, bool draw_uses_msaa, bool msaa_resolves_auto);
bool skia_rs_ganesh_core_caps_supports_dynamic_msaa_precheck(
        int32_t proxy_samples, int32_t internal_samples, bool enforce_32,
        int32_t backing_w, int32_t backing_h, size_t format_bpb, size_t stencil_bpp);

size_t skia_rs_ganesh_core_compute_combined_buffer_size(
        size_t bpp, int32_t w, int32_t h, int32_t mip_cnt, size_t row_align, size_t* out_offsets);
FfiConvertPixelsPlan skia_rs_ganesh_core_plan_convert_pixels(
        int32_t sw, int32_t sh, int32_t dw, int32_t dh,
        uint32_t sct, uint32_t dct, int32_t sat, int32_t dat,
        bool cs_eq, bool has_src, bool has_dst, bool flip_y);
bool skia_rs_ganesh_core_get_dst_swizzle_and_store(uint32_t ct, FfiStorePlan* out_plan);
void skia_rs_ganesh_core_pack_rgb888x_to_rgb888(
        const uint8_t* src, size_t src_rb, uint8_t* dst, size_t dst_rb, size_t w, size_t h);
void skia_rs_ganesh_core_unpack_rgb888_to_rgb888x(
        const uint8_t* src, size_t src_rb, uint8_t* dst, size_t dst_rb, size_t w, size_t h);
void skia_rs_ganesh_core_copy_pixels_rows(
        const uint8_t* src, size_t src_rb, uint8_t* dst, size_t dst_rb,
        size_t tight_rb, size_t h, bool flip_y);
void skia_rs_ganesh_core_clear_rgb888_image(
        uint8_t* dst, size_t dst_rb, size_t w, size_t h, const float* color4);

bool skia_rs_ganesh_core_generate_distance_field(
        uint8_t* dst, size_t row_bytes, int32_t width, int32_t height, int32_t fill_type,
        const FfiPathEdge* edges, size_t edge_count,
        ContainsFallbackCb fallback_cb, void* fallback_ctx);

void skia_rs_ganesh_core_shader_var_format_decl(
        const char* layout, const char* extra, int32_t modifier,
        const char* type_str, const char* name, int32_t array_count,
        BytesOutCb out_cb, void* ctx);

void skia_rs_ganesh_core_stencil_face_reset(
        void* face, const void* user, bool has_clip, int32_t num_bits);
void skia_rs_ganesh_core_stencil_face_set_disabled(void* face);
void skia_rs_ganesh_core_stencil_settings_reset_from_user(
        void* settings, const uint16_t* cw_flags, const void* cw_user,
        const uint16_t* ccw_flags, const void* ccw_user, bool has_clip, int32_t num_bits);
void skia_rs_ganesh_core_stencil_settings_reset_from_other(void* dst, const void* src);
bool skia_rs_ganesh_core_stencil_settings_equals(const void* a, const void* b);
void skia_rs_ganesh_core_stencil_settings_gen_key_parts(
        const void* settings, bool include_refs, uint32_t* out_flags,
        size_t* out_face_count, uint8_t* out_cw10, uint8_t* out_ccw10);

int32_t skia_rs_ganesh_core_style_key_size(
        const FfiStyleKeyParams* params, int32_t apply, uint32_t flags);
int32_t skia_rs_ganesh_core_style_write_key(
        const FfiStyleKeyParams* params, int32_t apply, float scale, uint32_t flags,
        uint32_t* out_key);
bool skia_rs_ganesh_core_style_should_extract_dash(int32_t stroke_style);
uint32_t skia_rs_ganesh_core_style_decide_apply_to_path(
        bool has_pe, bool pe_applied, bool stroke_need_to_apply, int32_t remaining_style);

uint32_t skia_rs_ganesh_core_test_random_color(FfiSkRandomState* rng);
uint8_t skia_rs_ganesh_core_test_random_coverage(FfiSkRandomState* rng);
void skia_rs_ganesh_core_test_wrap_modes(FfiSkRandomState* rng, uint32_t* out2);
size_t skia_rs_ganesh_core_test_select_matrix_index(
        FfiSkRandomState* rng, bool inc_non_persp, bool inc_persp);
void skia_rs_ganesh_core_test_random_stroke_rec(FfiSkRandomState* rng, FfiRandomStrokeRec* out);
bool skia_rs_ganesh_core_test_random_style(
        FfiSkRandomState* rng, FfiRandomStrokeRec* out_stroke, DashIntervalsCb dash_cb, void* ctx);

void skia_rs_ganesh_core_skgr_image_id_key_words(
        uint32_t image_id, int32_t l, int32_t t, int32_t r, int32_t b, uint32_t* out5);
bool skia_rs_ganesh_core_skgr_adjust_mipmapped(
        bool req, bool caps_mip, int32_t w, int32_t h);
uint32_t skia_rs_ganesh_core_skgr_choose_bmp_colortype(uint32_t src_ct, bool default_valid);
void skia_rs_ganesh_core_skgr_color_to_pm4f(
        uint32_t sk_color, const SkColorSpaceXformSteps* steps, EvalTfCb eval_tf, float* out4);
void skia_rs_ganesh_core_skgr_color4f_prep_for_dst(
        const float* color4, const SkColorSpaceXformSteps* steps, EvalTfCb eval_tf, float* out4);
bool skia_rs_ganesh_core_skgr_blender_requires_shader(bool has_mode, int32_t mode);
const char* skia_rs_ganesh_core_skgr_dither_sksl();
void skia_rs_ganesh_core_skgr_clamp_pm4f(const float* in4, float* out4);
bool skia_rs_ganesh_core_skgr_needs_manual_clamp(uint32_t ct);
bool skia_rs_ganesh_core_skgr_should_apply_dither(bool has_fp, float range, bool avoid);

}  // extern "C"

static skgpu::Swizzle swizzle_from_key(uint16_t k) {
    static constexpr char kMap[6] = {'r', 'g', 'b', 'a', '0', '1'};
    return skgpu::Swizzle(kMap[(k >> 0) & 0xF],
                          kMap[(k >> 4) & 0xF],
                          kMap[(k >> 8) & 0xF],
                          kMap[(k >> 12) & 0xF]);
}

static uint32_t workarounds_to_mask(const GrDriverBugWorkarounds& w) {
    uint32_t mask = 0;
    uint32_t bit = 0;
#define GPU_OP(type, name) \
    if (w.name) { mask |= (1u << bit); } \
    ++bit;
    GPU_DRIVER_BUG_WORKAROUNDS(GPU_OP)
#undef GPU_OP
    return mask;
}

static void workarounds_from_mask(GrDriverBugWorkarounds& w, uint32_t mask) {
    uint32_t bit = 0;
#define GPU_OP(type, name) \
    w.name = ((mask & (1u << bit)) != 0); \
    ++bit;
    GPU_DRIVER_BUG_WORKAROUNDS(GPU_OP)
#undef GPU_OP
}

static float eval_skcms_tf(const skcms_TransferFunction* tf, float x) {
    return skcms_TransferFunction_eval(tf, x);
}

#ifdef SK_ENABLE_DUMP_GPU
static void json_bool_cb(const char* k, size_t kl, bool v, void* ctx) {
    std::string key(k, kl);
    static_cast<SkJSONWriter*>(ctx)->appendBool(key.c_str(), v);
}
static void json_s32_cb(const char* k, size_t kl, int32_t v, void* ctx) {
    std::string key(k, kl);
    static_cast<SkJSONWriter*>(ctx)->appendS32(key.c_str(), v);
}
static void json_hex_u32_cb(const char* k, size_t kl, uint32_t v, void* ctx) {
    std::string key(k, kl);
    static_cast<SkJSONWriter*>(ctx)->appendHexU32(key.c_str(), v);
}
static void json_str_cb(const char* k, size_t kl, const char* v, size_t vl, void* ctx) {
    std::string key(k, kl);
    std::string val(v, vl);
    static_cast<SkJSONWriter*>(ctx)->appendCString(key.c_str(), val.c_str());
}
#endif

static SkRasterPipelineOp load_op_from_u32(uint32_t v) {
    switch (v) {
        case 0: return SkRasterPipelineOp::load_a8;
        case 1: return SkRasterPipelineOp::load_a16;
        case 2: return SkRasterPipelineOp::load_565;
        case 3: return SkRasterPipelineOp::load_4444;
        case 4: return SkRasterPipelineOp::load_8888;
        case 5: return SkRasterPipelineOp::load_rg88;
        case 6: return SkRasterPipelineOp::load_1010102;
        case 7: return SkRasterPipelineOp::load_10x6;
        case 8: return SkRasterPipelineOp::load_af16;
        case 9: return SkRasterPipelineOp::load_f16;
        case 10: return SkRasterPipelineOp::load_rg1616;
        case 11: return SkRasterPipelineOp::load_16161616;
        case 12: return SkRasterPipelineOp::load_rf16;
        case 13: return SkRasterPipelineOp::load_rgf16;
        case 14: return SkRasterPipelineOp::load_f32;
        case 15: return SkRasterPipelineOp::load_r16;
        default: SK_ABORT("unexpected LoadOp");
    }
}

static SkRasterPipelineOp store_op_from_u32(uint32_t v) {
    switch (v) {
        case 0: return SkRasterPipelineOp::store_a8;
        case 1: return SkRasterPipelineOp::store_a16;
        case 2: return SkRasterPipelineOp::store_565;
        case 3: return SkRasterPipelineOp::store_4444;
        case 4: return SkRasterPipelineOp::store_8888;
        case 5: return SkRasterPipelineOp::store_rg88;
        case 6: return SkRasterPipelineOp::store_1010102;
        case 7: return SkRasterPipelineOp::store_10x6;
        case 8: return SkRasterPipelineOp::store_f16;
        case 9: return SkRasterPipelineOp::store_rg1616;
        case 10: return SkRasterPipelineOp::store_16161616;
        case 11: return SkRasterPipelineOp::store_rf16;
        case 12: return SkRasterPipelineOp::store_rgf16;
        case 13: return SkRasterPipelineOp::store_af16;
        case 14: return SkRasterPipelineOp::store_f32;
        case 15: return SkRasterPipelineOp::store_r16;
        default: SK_ABORT("unexpected StoreOp");
    }
}

}  // namespace

// ============================================================================
// 1. GrDriverBugWorkarounds.cpp
// ============================================================================

GrDriverBugWorkarounds::GrDriverBugWorkarounds(
        const std::vector<int>& enabled_driver_bug_workarounds) {
    uint32_t mask = 0;
    if (skia_rs_ganesh_core_workarounds_from_ids(
                enabled_driver_bug_workarounds.data(),
                enabled_driver_bug_workarounds.size(),
                &mask) != 0) {
        SK_ABORT("Not implemented");
    }
    workarounds_from_mask(*this, mask);
}

void GrDriverBugWorkarounds::applyOverrides(const GrDriverBugWorkarounds& workarounds) {
    uint32_t merged = skia_rs_ganesh_core_workarounds_apply_overrides(
            workarounds_to_mask(*this), workarounds_to_mask(workarounds));
    workarounds_from_mask(*this, merged);
}

// ============================================================================
// 2. GrShaderCaps.cpp
// ============================================================================

static FfiShaderCapsState pack_shader_caps(const GrShaderCaps& c) {
    return FfiShaderCapsState{
            c.fShaderDerivativeSupport,
            c.fDstReadInShaderSupport,
            c.fDualSourceBlendingSupport,
            c.fIntegerSupport,
            c.fNonsquareMatrixSupport,
            c.fInverseHyperbolicSupport,
            c.fFBFetchSupport,
            c.fUsesPrecisionModifiers,
            c.fCanUseVoidInSequenceExpressions,
            c.fCanUseMinAndAbsTogether,
            c.fCanUseFractForNegativeValues,
            c.fMustForceNegatedAtanParamToFloat,
            c.fMustForceNegatedLdexpParamToMultiply,
            c.fAtan2ImplementedAsAtanYOverX,
            c.fMustDoOpBetweenFloorAndAbs,
            c.fRequiresLocalOutputColorForFBFetch,
            c.fMustObfuscateUniformColor,
            c.fMustGuardDivisionEvenAfterExplicitZeroCheck,
            c.fCanUseFragCoord,
            c.fRewriteSwitchStatements,
            c.fMustWriteToFragColor,
            c.fNoDefaultPrecisionForExternalSamplers,
            c.fRewriteMatrixVectorMultiply,
            c.fRewriteMatrixComparisons,
            c.fPerlinNoiseRoundingFix,
            c.fMustDeclareFragmentFrontFacing,
            c.fCannotUseRelaxedPrecisionOnImageSample,
            c.fFlatInterpolationSupport,
            c.fPreferFlatInterpolation,
            c.fNoPerspectiveInterpolationSupport,
            c.fSampleMaskSupport,
            c.fExternalTextureSupport,
            c.fVertexIDSupport,
            c.fInfinitySupport,
            c.fNonconstantArrayIndexSupport,
            c.fBitManipulationSupport,
            c.fFloatIs32Bits,
            c.fHalfIs32Bits,
            c.fHasLowFragmentPrecision,
            c.fBuiltinFMASupport,
            c.fBuiltinDeterminantSupport,
            c.fReducedShaderMode,
            c.fMaxFragmentSamplers,
            static_cast<uint32_t>(c.fAdvBlendEqInteraction),
    };
}

#ifdef SK_ENABLE_DUMP_GPU
void GrShaderCaps::dumpJSON(SkJSONWriter* writer) const {
    writer->beginObject();
    FfiShaderCapsState state = pack_shader_caps(*this);
    skia_rs_ganesh_core_shader_caps_dump_json(
            &state, json_bool_cb, json_s32_cb, json_str_cb, writer);
    writer->endObject();
}
#else
void GrShaderCaps::dumpJSON(SkJSONWriter* writer) const {}
#endif

void GrShaderCaps::applyOptionsOverrides(const GrContextOptions& options) {
    FfiShaderCapsState state = pack_shader_caps(*this);
    FfiShaderCapsOptions opts{};
    opts.disable_driver_correctness_workarounds = options.fDisableDriverCorrectnessWorkarounds;
    opts.reduced_shader_variations = options.fReducedShaderVariations;
#if defined(GPU_TEST_UTILS)
    opts.suppress_dual_source_blending = options.fSuppressDualSourceBlending;
    opts.suppress_framebuffer_fetch = options.fSuppressFramebufferFetch;
    constexpr bool kTestUtils = true;
#else
    constexpr bool kTestUtils = false;
#endif
    bool ok = skia_rs_ganesh_core_shader_caps_apply_overrides(&state, &opts, kTestUtils);
    SkASSERT(ok);
    (void)ok;
    fReducedShaderMode = state.reduced_shader_mode;
    fDualSourceBlendingSupport = state.dual_source_blending_support;
    fFBFetchSupport = state.fb_fetch_support;
}

// ============================================================================
// 3. GrCaps.cpp
// ============================================================================

GrCaps::GrCaps(const GrContextOptions& options) {
    fNPOTTextureTileSupport = false;
    fMipmapSupport = false;
    fAnisoSupport = false;
    fReuseScratchTextures = true;
    fReuseScratchBuffers = true;
    fGpuTracingSupport = false;
    fOversizedStencilSupport = false;
    fTextureBarrierSupport = false;
    fSampleLocationsSupport = false;
    fDrawInstancedSupport = false;
    fNativeDrawIndirectSupport = false;
    fUseClientSideIndirectBuffers = false;
    fConservativeRasterSupport = false;
    fWireframeSupport = false;
    fMSAAResolvesAutomatically = false;
    fPreferDiscardableMSAAAttachment = false;
    fUsePrimitiveRestart = false;
    fPreferClientSideDynamicBuffers = false;
    fPreferFullscreenClears = false;
    fDiscardStencilValuesAfterRenderPass = false;
    fClearsAreFasterThanLoads = false;
    fTwoSidedStencilRefsAndMasksMustMatch = false;
    fMustClearUploadedBufferData = false;
    fShouldInitializeTextures = false;
    fBuffersAreInitiallyZero = false;
    fSupportsAHardwareBufferImages = false;
    fSemaphoreSupport = false;
    fBackendSemaphoreSupport = false;
    fFinishedProcAsyncCallbackSupport = false;
    fCrossContextTextureSupport = false;
    fHalfFloatVertexAttributeSupport = false;
    fDynamicStateArrayGeometryProcessorTextureSupport = false;
    fSupportsProtectedContent = false;
    fPerformPartialClearsAsDraws = false;
    fPerformColorClearsAsDraws = false;
    fAvoidLargeIndexBufferDraws = false;
    fPerformStencilClearsAsDraws = false;
    fTransferFromBufferToTextureSupport = false;
    fTransferFromSurfaceToBufferSupport = false;
    fTransferFromBufferToBufferSupport = false;
    fWritePixelsRowBytesSupport = false;
    fTransferPixelsToRowBytesSupport = false;
    fReadPixelsRowBytesSupport = false;
    fShouldCollapseSrcOverToSrcWhenAble = false;
    fMustSyncGpuDuringAbandon = true;
    fDisableTessellationPathRenderer = false;

    fBlendEquationSupport = kBasic_BlendEquationSupport;
    fAdvBlendEqDisableFlags = 0;

    fMapBufferFlags = kNone_MapFlags;

    fMaxVertexAttributes = 0;
    fMaxRenderTargetSize = 1;
    fMaxPreferredRenderTargetSize = 1;
    fMaxTextureSize = 1;
    fMaxWindowRectangles = 0;
    fInternalMultisampleCount = 0;

    fSuppressPrints = options.fSuppressPrints;
#if defined(GPU_TEST_UTILS)
    fWireframeMode = options.fWireframeMode;
#else
    fWireframeMode = false;
#endif
    fBufferMapThreshold = options.fBufferMapThreshold;
    fAvoidStencilBuffers = false;
    fAvoidWritePixelsFastPath = false;
    fNativeDrawIndexedIndirectIsBroken = false;
    fAvoidReorderingRenderTasks = false;
    fAvoidDithering = false;
    fAvoidLineDraws = false;
    fEnforceImageFootprintFitsIn32Bits = false;
    fDisablePerspectiveSDFText = false;

    fPreferVRAMUseOverFlushes = true;
    fClampToBorderSupport = true;
    fDriverBugWorkarounds = options.fDriverBugWorkarounds;
}

static FfiCapsOverrideState pack_caps_override(
        const GrCaps& c, uint32_t advBlendEqDisableFlags, int32_t internalMsaa, uint32_t wbMask) {
    return FfiCapsOverrideState{
            c.nativeDrawIndirectSupport(),
            c.useClientSideIndirectBuffers(),
            c.disableTessellationPathRenderer(),
            c.avoidStencilBuffers(),
            c.avoidWritePixelsFastPath(),
            c.nativeDrawIndexedIndirectIsBroken(),
            advBlendEqDisableFlags,
            c.performColorClearsAsDraws(),
            c.performStencilClearsAsDraws(),
            c.maxTextureSize(),
            c.maxRenderTargetSize(),
            c.maxPreferredRenderTargetSize(),
            static_cast<uint32_t>(c.blendEquationSupport()),
            c.shouldInitializeTextures(),
            c.writePixelsRowBytesSupport(),
            c.transferPixelsToRowBytesSupport(),
            c.mipmapSupport(),
            c.maxWindowRectangles(),
            internalMsaa,
            wbMask,
    };
}

void GrCaps::finishInitialization(const GrContextOptions& options) {
    FfiCapsOverrideState st = pack_caps_override(
            *this, fAdvBlendEqDisableFlags, fInternalMultisampleCount,
            workarounds_to_mask(fDriverBugWorkarounds));
    skia_rs_ganesh_core_caps_prepare_indirect_buffers(&st);
    fUseClientSideIndirectBuffers = st.use_client_side_indirect_buffers;

    this->applyOptionsOverrides(options);

    st = pack_caps_override(
            *this, fAdvBlendEqDisableFlags, fInternalMultisampleCount,
            workarounds_to_mask(fDriverBugWorkarounds));
    skia_rs_ganesh_core_caps_clamp_rt_sizes(&st);
    fMaxRenderTargetSize = st.max_render_target_size;
    fMaxPreferredRenderTargetSize = st.max_preferred_render_target_size;

    this->initSkCaps(this->shaderCaps());
}

void GrCaps::applyOptionsOverrides(const GrContextOptions& options) {
    fShaderCaps->applyOptionsOverrides(options);
    this->onApplyOptionsOverrides(options);

    FfiCapsOverrideState st = pack_caps_override(
            *this, fAdvBlendEqDisableFlags, fInternalMultisampleCount,
            workarounds_to_mask(fDriverBugWorkarounds));

    FfiCapsApplyOptions opts{};
    opts.disable_driver_correctness_workarounds = options.fDisableDriverCorrectnessWorkarounds;
    opts.use_draw_instead_of_clear = static_cast<uint32_t>(options.fUseDrawInsteadOfClear);
    opts.max_texture_size_override = options.fMaxTextureSizeOverride;
#if defined(GPU_TEST_UTILS)
    opts.suppress_advanced_blend_equations = options.fSuppressAdvancedBlendEquations;
    opts.clear_all_textures = options.fClearAllTextures;
    opts.disallow_write_and_transfer_pixel_row_bytes =
            options.fDisallowWriteAndTransferPixelRowBytes;
    constexpr bool kTestUtils = true;
#else
    constexpr bool kTestUtils = false;
#endif
    opts.suppress_mipmap_support = options.fSuppressMipmapSupport;
    opts.internal_multisample_count = options.fInternalMultisampleCount;
    opts.avoid_stencil_buffers = options.fAvoidStencilBuffers;
    opts.disable_tessellation_path_renderer = options.fDisableTessellationPathRenderer;
    opts.driver_bug_workarounds_mask = workarounds_to_mask(options.fDriverBugWorkarounds);

    FfiCapsOverrideResult res = skia_rs_ganesh_core_caps_apply_overrides(&st, &opts, kTestUtils);
    SkASSERT(res.workarounds_assert_ok);
    if (res.capped_window_rectangles) {
        SkDebugf("WARNING: capping window rectangles at %i. HW advertises support for %i.\n",
                 GrWindowRectangles::kMaxWindows, res.original_window_rectangles);
    }

    fPerformColorClearsAsDraws = st.perform_color_clears_as_draws;
    fPerformStencilClearsAsDraws = st.perform_stencil_clears_as_draws;
    fMaxTextureSize = st.max_texture_size;
    fBlendEquationSupport = static_cast<BlendEquationSupport>(st.blend_equation_support);
    fShouldInitializeTextures = st.should_initialize_textures;
    fWritePixelsRowBytesSupport = st.write_pixels_row_bytes_support;
    fTransferPixelsToRowBytesSupport = st.transfer_pixels_to_row_bytes_support;
    fMipmapSupport = st.mipmap_support;
    fMaxWindowRectangles = st.max_window_rectangles;
    fInternalMultisampleCount = st.internal_multisample_count;
    fAvoidStencilBuffers = st.avoid_stencil_buffers;
    workarounds_from_mask(fDriverBugWorkarounds, st.driver_bug_workarounds_mask);
    fDisableTessellationPathRenderer = st.disable_tessellation_path_renderer;
}

#ifdef SK_ENABLE_DUMP_GPU
void GrCaps::dumpJSON(SkJSONWriter* writer) const {
    writer->beginObject();
    FfiCapsDumpState ds{
            fNPOTTextureTileSupport,
            fMipmapSupport,
            fAnisoSupport,
            fReuseScratchTextures,
            fReuseScratchBuffers,
            fGpuTracingSupport,
            fOversizedStencilSupport,
            fTextureBarrierSupport,
            fSampleLocationsSupport,
            fDrawInstancedSupport,
            fNativeDrawIndirectSupport,
            fUseClientSideIndirectBuffers,
            fConservativeRasterSupport,
            fWireframeSupport,
            fMSAAResolvesAutomatically,
            fUsePrimitiveRestart,
            fPreferClientSideDynamicBuffers,
            fPreferFullscreenClears,
            fDiscardStencilValuesAfterRenderPass,
            fClearsAreFasterThanLoads,
            fTwoSidedStencilRefsAndMasksMustMatch,
            fMustClearUploadedBufferData,
            fShouldInitializeTextures,
            fBuffersAreInitiallyZero,
            fSupportsAHardwareBufferImages,
            fSemaphoreSupport,
            fBackendSemaphoreSupport,
            fFinishedProcAsyncCallbackSupport,
            fCrossContextTextureSupport,
            fHalfFloatVertexAttributeSupport,
            fDynamicStateArrayGeometryProcessorTextureSupport,
            fSupportsProtectedContent,
            fPerformPartialClearsAsDraws,
            fPerformColorClearsAsDraws,
            fAvoidLargeIndexBufferDraws,
            fPerformStencilClearsAsDraws,
            fTransferFromBufferToTextureSupport,
            fTransferFromSurfaceToBufferSupport,
            fWritePixelsRowBytesSupport,
            fTransferPixelsToRowBytesSupport,
            fReadPixelsRowBytesSupport,
            fDisableTessellationPathRenderer,
            fClampToBorderSupport,
            fPreferVRAMUseOverFlushes,
            fAvoidStencilBuffers,
            fAvoidWritePixelsFastPath,
            fNativeDrawIndexedIndirectIsBroken,
            fAvoidReorderingRenderTasks,
            fAvoidDithering,
            fDisablePerspectiveSDFText,
            fAdvBlendEqDisableFlags,
            fMaxVertexAttributes,
            fMaxTextureSize,
            fMaxRenderTargetSize,
            fMaxPreferredRenderTargetSize,
            fMaxWindowRectangles,
            fInternalMultisampleCount,
            static_cast<uint32_t>(fBlendEquationSupport),
            fMapBufferFlags,
    };
    skia_rs_ganesh_core_caps_dump_json(
            &ds, json_bool_cb, json_s32_cb, json_hex_u32_cb, json_str_cb, writer);

    this->onDumpJSON(writer);
    writer->appendName("shaderCaps");
    this->shaderCaps()->dumpJSON(writer);
    writer->endObject();
}
#else
void GrCaps::dumpJSON(SkJSONWriter* writer) const {}
#endif

bool GrCaps::surfaceSupportsWritePixels(const GrSurface* surface) const {
    return surface->readOnly() ? false : this->onSurfaceSupportsWritePixels(surface);
}

bool GrCaps::canCopySurface(const GrSurfaceProxy* dst, const SkIRect& dstRect,
                            const GrSurfaceProxy* src, const SkIRect& srcRect) const {
    if (!skia_rs_ganesh_core_caps_can_copy_surface_precheck(
                dst->readOnly(),
                dst->backendFormat() == src->backendFormat(),
                dst->dimensions().width(), dst->dimensions().height(),
                dstRect.fLeft, dstRect.fTop, dstRect.fRight, dstRect.fBottom,
                src->dimensions().width(), src->dimensions().height(),
                srcRect.fLeft, srcRect.fTop, srcRect.fRight, srcRect.fBottom)) {
        return false;
    }
    return this->onCanCopySurface(dst, dstRect, src, srcRect);
}

bool GrCaps::imageFootprintFitsInto32Bits(SkISize dimensions,
                                          const GrBackendFormat& format,
                                          int actualSampleCnt) const {
    const size_t stencilBpp = this->avoidStencilBuffers() ? 0 : this->maxStencilBytesPerBlock();
    return skia_rs_ganesh_core_caps_image_footprint_fits_32(
            dimensions.width(), dimensions.height(),
            GrBackendFormatBytesPerBlock(format), stencilBpp, actualSampleCnt);
}

int GrCaps::getRenderTargetSampleCount(int requestedCount,
                                       const GrBackendFormat& format,
                                       SkISize dimensions) const {
    int count = this->getRenderTargetSampleCount(requestedCount, format);
    if (count > 1 && fEnforceImageFootprintFitsIn32Bits) {
        const size_t stencilBpp = this->avoidStencilBuffers() ? 0 : this->maxStencilBytesPerBlock();
        return skia_rs_ganesh_core_caps_adjust_rt_sample_count(
                count, true, dimensions.width(), dimensions.height(),
                GrBackendFormatBytesPerBlock(format), stencilBpp);
    }
    return count;
}

bool GrCaps::validateSurfaceParams(const SkISize& dimensions, const GrBackendFormat& format,
                                   GrRenderable renderable, int renderTargetSampleCnt,
                                   skgpu::Mipmapped mipped, GrTextureType textureType) const {
    bool isTexturable = (textureType != GrTextureType::kNone)
                                ? this->isFormatTexturable(format, textureType)
                                : true;
    bool isRenderable = (renderable == GrRenderable::kYes)
                                ? this->isFormatRenderable(format, renderTargetSampleCnt)
                                : false;
    int rtSampleCntForDims = (renderable == GrRenderable::kYes && isRenderable &&
                              dimensions.width() >= 1 && dimensions.height() >= 1 &&
                              dimensions.width() <= this->maxRenderTargetSize() &&
                              dimensions.height() <= this->maxRenderTargetSize())
                                     ? this->getRenderTargetSampleCount(
                                               renderTargetSampleCnt, format, dimensions)
                                     : 0;
    return skia_rs_ganesh_core_caps_validate_surface_params(
            dimensions.width(), dimensions.height(),
            static_cast<uint32_t>(textureType), isTexturable,
            mipped == skgpu::Mipmapped::kYes, this->mipmapSupport(),
            renderable == GrRenderable::kYes, renderTargetSampleCnt,
            isRenderable, this->maxRenderTargetSize(), rtSampleCntForDims,
            this->maxTextureSize());
}

GrCaps::SupportedRead GrCaps::supportedReadPixelsColorType(GrColorType srcColorType,
                                                           const GrBackendFormat& srcFormat,
                                                           GrColorType dstColorType) const {
    SupportedRead read = this->onSupportedReadPixelsColorType(srcColorType, srcFormat, dstColorType);
    read.fOffsetAlignmentForTransferBuffer = skia_rs_ganesh_core_caps_adjust_read_alignment(
            static_cast<uint32_t>(read.fColorType), read.fOffsetAlignmentForTransferBuffer);
    return read;
}

GrBackendFormat GrCaps::getDefaultBackendFormat(GrColorType colorType,
                                                GrRenderable renderable) const {
    if (colorType == GrColorType::kUnknown) {
        return {};
    }
    auto format = this->onGetDefaultBackendFormat(colorType);
    if (!this->isFormatTexturable(format, GrTextureType::k2D)) {
        return {};
    }
    if (!this->areColorTypeAndFormatCompatible(colorType, format)) {
        return {};
    }
    if (this->supportedWritePixelsColorType(colorType, format, colorType).fColorType ==
        GrColorType::kUnknown) {
        return {};
    }
    if (renderable == GrRenderable::kYes &&
        !this->isFormatAsColorTypeRenderable(colorType, format)) {
        return {};
    }
    return format;
}

bool GrCaps::areColorTypeAndFormatCompatible(GrColorType grCT,
                                             const GrBackendFormat& format) const {
    SkTextureCompressionType compression = GrBackendFormatToCompressionType(format);
    int32_t pre = skia_rs_ganesh_core_caps_ct_format_compat_precheck(
            static_cast<uint32_t>(grCT), static_cast<uint32_t>(compression));
    if (pre >= 0) {
        return pre != 0;
    }
    return this->onAreColorTypeAndFormatCompatible(grCT, format);
}

skgpu::Swizzle GrCaps::getReadSwizzle(const GrBackendFormat& format, GrColorType colorType) const {
    SkTextureCompressionType compression = GrBackendFormatToCompressionType(format);
    bool valid = false;
    uint16_t key = 0;
    if (skia_rs_ganesh_core_caps_read_swizzle_precheck(
                static_cast<uint32_t>(colorType), static_cast<uint32_t>(compression),
                &valid, &key)) {
        if (valid) {
            return swizzle_from_key(key);
        }
        SkDEBUGFAILF("Illegal color type (%d) and compressed format (%d) combination.",
                     (int)colorType, (int)compression);
        return {};
    }
    return this->onGetReadSwizzle(format, colorType);
}

bool GrCaps::isFormatCompressed(const GrBackendFormat& format) const {
    return GrBackendFormatToCompressionType(format) != SkTextureCompressionType::kNone;
}

GrDstSampleFlags GrCaps::getDstSampleFlagsForProxy(const GrRenderTargetProxy* rt,
                                                   bool drawUsesMSAA) const {
    SkASSERT(rt);
    if (skia_rs_ganesh_core_caps_can_query_dst_sample_flags(
                this->textureBarrierSupport(), drawUsesMSAA, this->msaaResolvesAutomatically())) {
        return this->onGetDstSampleFlagsForProxy(rt);
    }
    return GrDstSampleFlags::kNone;
}

bool GrCaps::supportsDynamicMSAA(const GrRenderTargetProxy* rtProxy) const {
    const int internalSamples = this->internalMultisampleCount(rtProxy->backendFormat());
    const size_t stencilBpp = this->avoidStencilBuffers() ? 0 : this->maxStencilBytesPerBlock();
    return skia_rs_ganesh_core_caps_supports_dynamic_msaa_precheck(
                   rtProxy->numSamples(), internalSamples, fEnforceImageFootprintFitsIn32Bits,
                   rtProxy->backingStoreDimensions().width(),
                   rtProxy->backingStoreDimensions().height(),
                   GrBackendFormatBytesPerBlock(rtProxy->backendFormat()), stencilBpp) &&
           this->onSupportsDynamicMSAA(rtProxy);
}

std::tuple<GrColorType, GrBackendFormat> GrCaps::getFallbackColorTypeAndFormat(
        GrColorType ct, int sampleCnt) const {
    do {
        auto format = this->getDefaultBackendFormat(ct, GrRenderable::kYes);
        if (format.isValid() && this->isFormatRenderable(format, sampleCnt)) {
            return {ct, format};
        }
        ct = static_cast<GrColorType>(
                skia_rs_ganesh_core_caps_color_type_fallback(static_cast<uint32_t>(ct)));
    } while (ct != GrColorType::kUnknown);
    return {GrColorType::kUnknown, {}};
}

// ============================================================================
// 4. GrDataUtils.cpp
// ============================================================================

size_t GrComputeCombinedBufferSize(size_t bytesPerPixel, SkISize baseDimensions,
                                   TArray<size_t>* individualMipOffsets, int mipLevelCount,
                                   size_t rowAlignment) {
    SkASSERT(individualMipOffsets && individualMipOffsets->empty());
    SkASSERT(mipLevelCount >= 1);
    SkASSERT(rowAlignment > 0 && rowAlignment % bytesPerPixel == 0);

    individualMipOffsets->resize_back(mipLevelCount);
    size_t total = skia_rs_ganesh_core_compute_combined_buffer_size(
            bytesPerPixel, baseDimensions.width(), baseDimensions.height(),
            mipLevelCount, rowAlignment, individualMipOffsets->data());
    return total;
}

bool GrConvertPixels(const GrPixmap& dst, const GrCPixmap& src, bool flipY) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    FfiConvertPixelsPlan plan = skia_rs_ganesh_core_plan_convert_pixels(
            src.width(), src.height(), dst.width(), dst.height(),
            static_cast<uint32_t>(src.colorType()), static_cast<uint32_t>(dst.colorType()),
            static_cast<int32_t>(src.alphaType()), static_cast<int32_t>(dst.alphaType()),
            SkColorSpace::Equals(src.colorSpace(), dst.colorSpace()),
            src.hasPixels(), dst.hasPixels(), flipY);

    switch (plan.kind) {
        case 0:
            return false;
        case 1: {
            GrPixmap temp = GrPixmap::Allocate(dst.info().makeColorType(GrColorType::kRGB_888x));
            if (!GrConvertPixels(temp, src, flipY)) {
                return false;
            }
            skia_rs_ganesh_core_pack_rgb888x_to_rgb888(
                    static_cast<const uint8_t*>(temp.addr()), temp.rowBytes(),
                    static_cast<uint8_t*>(dst.addr()), dst.rowBytes(),
                    static_cast<size_t>(dst.width()), static_cast<size_t>(dst.height()));
            return true;
        }
        case 2: {
            GrPixmap temp = GrPixmap::Allocate(src.info().makeColorType(GrColorType::kRGB_888x));
            skia_rs_ganesh_core_unpack_rgb888_to_rgb888x(
                    static_cast<const uint8_t*>(src.addr()), src.rowBytes(),
                    static_cast<uint8_t*>(temp.addr()), temp.rowBytes(),
                    static_cast<size_t>(src.width()), static_cast<size_t>(src.height()));
            return GrConvertPixels(dst, temp, flipY);
        }
        case 3: {
            skia_rs_ganesh_core_copy_pixels_rows(
                    static_cast<const uint8_t*>(src.addr()), src.rowBytes(),
                    static_cast<uint8_t*>(dst.addr()), dst.rowBytes(),
                    plan.tight_row_bytes, static_cast<size_t>(dst.height()), plan.flip_y);
            return true;
        }
        default:
            break;
    }

    size_t srcBpp = src.info().bpp();
    size_t dstBpp = dst.info().bpp();
    SkASSERT(dst.rowBytes() % dstBpp == 0);
    SkASSERT(src.rowBytes() % srcBpp == 0);

    std::optional<SkColorSpaceXformSteps> steps;
    if (plan.alpha_or_cs_conversion) {
        steps.emplace(src.colorSpace(), src.alphaType(), dst.colorSpace(), dst.alphaType());
    }

    int cnt = 1;
    int height = src.height();
    SkRasterPipelineContexts::MemoryCtx
            srcCtx{const_cast<void*>(src.addr()), SkToInt(src.rowBytes() / srcBpp)},
            dstCtx{dst.addr(), SkToInt(dst.rowBytes() / dstBpp)};

    if (flipY) {
        srcCtx.pixels = static_cast<char*>(srcCtx.pixels) + src.rowBytes() * (height - 1);
        std::swap(cnt, height);
    }

    SkRasterPipeline_<256> pipeline;
    pipeline.append(load_op_from_u32(plan.load_op), &srcCtx);
    if (plan.has_conversion) {
        swizzle_from_key(plan.load_swizzle_key).apply(&pipeline);
        if (plan.src_is_srgb) {
            pipeline.appendTransferFunction(*skcms_sRGB_TransferFunction());
        }
        if (plan.alpha_or_cs_conversion) {
            steps->apply(&pipeline);
        }
        if (plan.lum_mode == 1) {
            pipeline.append(SkRasterPipelineOp::bt709_luminance_or_luma_to_rgb);
        } else if (plan.lum_mode == 2) {
            pipeline.append(SkRasterPipelineOp::bt709_luminance_or_luma_to_alpha);
            SkASSERT(!plan.dst_is_srgb);
        }
        if (plan.dst_is_srgb) {
            pipeline.appendTransferFunction(*skcms_sRGB_Inverse_TransferFunction());
        }
        swizzle_from_key(plan.store_swizzle_key).apply(&pipeline);
    } else {
        swizzle_from_key(plan.combined_swizzle_key).apply(&pipeline);
    }
    pipeline.append(store_op_from_u32(plan.store_op), &dstCtx);
    auto pipelineFn = pipeline.compile();
    for (int i = 0; i < cnt; ++i) {
        pipelineFn(0, 0, src.width(), height);
        srcCtx.pixels = static_cast<char*>(srcCtx.pixels) - src.rowBytes();
        dstCtx.pixels = static_cast<char*>(dstCtx.pixels) + dst.rowBytes();
    }
    return true;
}

bool GrClearImage(const GrImageInfo& dstInfo, void* dst, size_t dstRB, std::array<float, 4> color) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    if (!dstInfo.isValid() || !dst || dstRB < dstInfo.minRowBytes()) {
        return false;
    }
    if (dstInfo.colorType() == GrColorType::kRGB_888) {
        skia_rs_ganesh_core_clear_rgb888_image(
                static_cast<uint8_t*>(dst), dstRB,
                static_cast<size_t>(dstInfo.width()), static_cast<size_t>(dstInfo.height()),
                color.data());
        return true;
    }

    FfiStorePlan sp{};
    if (!skia_rs_ganesh_core_get_dst_swizzle_and_store(
                static_cast<uint32_t>(dstInfo.colorType()), &sp)) {
        SK_ABORT("unexpected CT");
    }

    char block[64];
    SkArenaAlloc alloc(block, sizeof(block), 1024);
    SkRasterPipeline_<256> pipeline;
    pipeline.appendConstantColor(&alloc, color.data());
    if (sp.lum_mode == 1) {
        pipeline.append(SkRasterPipelineOp::bt709_luminance_or_luma_to_rgb);
    } else if (sp.lum_mode == 2) {
        pipeline.append(SkRasterPipelineOp::bt709_luminance_or_luma_to_alpha);
        SkASSERT(!sp.is_srgb);
    }
    if (sp.is_srgb) {
        pipeline.appendTransferFunction(*skcms_sRGB_Inverse_TransferFunction());
    }
    swizzle_from_key(sp.swizzle_key).apply(&pipeline);
    SkRasterPipelineContexts::MemoryCtx dstCtx{dst, SkToInt(dstRB / dstInfo.bpp())};
    pipeline.append(store_op_from_u32(sp.store_op), &dstCtx);
    pipeline.run(0, 0, dstInfo.width(), dstInfo.height());
    return true;
}

// ============================================================================
// 5. GrDistanceFieldGenFromVector.cpp
// ============================================================================

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
bool GrGenerateDistanceFieldFromPath(unsigned char* distanceField,
                                     const SkPath& path, const SkMatrix& drawMatrix,
                                     int width, int height, size_t rowBytes) {
    SkASSERT(distanceField);

    SkMatrix dfMatrix(drawMatrix);
    dfMatrix.postTranslate(SK_DistanceFieldPad, SK_DistanceFieldPad);

    if (!IsDistanceFieldSupportedFillType(path.getFillType())) {
        return false;
    }

    SkPath workingPath = path.makeTransform(dfMatrix);

    std::vector<FfiPathEdge> edges;
    SkPathEdgeIter iter(workingPath);
    while (auto e = iter.next()) {
        FfiPathEdge fe{};
        switch (e.fEdge) {
            case SkPathEdgeIter::Edge::kLine:
                fe.kind = 0;
                fe.pts[0] = e.fPts[0].fX; fe.pts[1] = e.fPts[0].fY;
                fe.pts[2] = e.fPts[1].fX; fe.pts[3] = e.fPts[1].fY;
                edges.push_back(fe);
                break;
            case SkPathEdgeIter::Edge::kQuad:
                fe.kind = 1;
                fe.pts[0] = e.fPts[0].fX; fe.pts[1] = e.fPts[0].fY;
                fe.pts[2] = e.fPts[1].fX; fe.pts[3] = e.fPts[1].fY;
                fe.pts[4] = e.fPts[2].fX; fe.pts[5] = e.fPts[2].fY;
                edges.push_back(fe);
                break;
            case SkPathEdgeIter::Edge::kConic:
                fe.kind = 2;
                fe.pts[0] = e.fPts[0].fX; fe.pts[1] = e.fPts[0].fY;
                fe.pts[2] = e.fPts[1].fX; fe.pts[3] = e.fPts[1].fY;
                fe.pts[4] = e.fPts[2].fX; fe.pts[5] = e.fPts[2].fY;
                fe.weight = iter.conicWeight();
                edges.push_back(fe);
                break;
            case SkPathEdgeIter::Edge::kCubic:
                fe.kind = 3;
                fe.pts[0] = e.fPts[0].fX; fe.pts[1] = e.fPts[0].fY;
                fe.pts[2] = e.fPts[1].fX; fe.pts[3] = e.fPts[1].fY;
                fe.pts[4] = e.fPts[2].fX; fe.pts[5] = e.fPts[2].fY;
                fe.pts[6] = e.fPts[3].fX; fe.pts[7] = e.fPts[3].fY;
                edges.push_back(fe);
                break;
            default:
                SkDEBUGFAIL("Unknown edge type");
                break;
        }
    }

    auto fallback = [](float x, float y, void* ctx) -> bool {
        return static_cast<const SkPath*>(ctx)->contains(x, y);
    };

    return skia_rs_ganesh_core_generate_distance_field(
            distanceField, rowBytes, width, height,
            static_cast<int32_t>(workingPath.getFillType()),
            edges.empty() ? nullptr : edges.data(), edges.size(),
            fallback, &workingPath);
}
#endif

// ============================================================================
// 6. GrShaderVar.cpp
// ============================================================================

void GrShaderVar::appendDecl(const GrShaderCaps* /*shaderCaps*/, SkString* out) const {
    skia_rs_ganesh_core_shader_var_format_decl(
            fLayoutQualifier.c_str(),
            fExtraModifiers.c_str(),
            static_cast<int32_t>(this->getTypeModifier()),
            SkSLTypeString(this->getType()),
            this->getName().c_str(),
            this->getArrayCount(),
            [](const uint8_t* ptr, size_t len, void* ctx) {
                static_cast<SkString*>(ctx)->append(reinterpret_cast<const char*>(ptr), len);
            },
            out);
}

// ============================================================================
// 7. GrStencilSettings.cpp
// ============================================================================

constexpr const GrUserStencilSettings gUnused(
    GrUserStencilSettings::StaticInit<
        0x0000,
        GrUserStencilTest::kAlwaysIfInClip,
        0xffff,
        GrUserStencilOp::kKeep,
        GrUserStencilOp::kKeep,
        0x0000>()
);

static_assert(kAll_StencilFlags == (gUnused.fCWFlags[0] & gUnused.fCCWFlags[0]));

const GrUserStencilSettings& GrUserStencilSettings::kUnused = gUnused;

void GrStencilSettings::reset(const GrUserStencilSettings& user, bool hasStencilClip,
                              int numStencilBits) {
    static_assert(sizeof(Face) == 10);
    static_assert(sizeof(GrUserStencilSettings::Face) == 10);
    skia_rs_ganesh_core_stencil_settings_reset_from_user(
            this, user.fCWFlags.data(), &user.fCWFace,
            user.fCCWFlags.data(), &user.fCCWFace,
            hasStencilClip, numStencilBits);
}

void GrStencilSettings::reset(const GrStencilSettings& that) {
    skia_rs_ganesh_core_stencil_settings_reset_from_other(this, &that);
}

bool GrStencilSettings::operator==(const GrStencilSettings& that) const {
    return skia_rs_ganesh_core_stencil_settings_equals(this, &that);
}

void GrStencilSettings::Face::reset(const GrUserStencilSettings::Face& user, bool hasStencilClip,
                                    int numStencilBits) {
    skia_rs_ganesh_core_stencil_face_reset(this, &user, hasStencilClip, numStencilBits);
}

void GrStencilSettings::Face::setDisabled() {
    skia_rs_ganesh_core_stencil_face_set_disabled(this);
}

static constexpr GrUserStencilSettings gZeroStencilClipBit(
    GrUserStencilSettings::StaticInit<
        0x0000,
        GrUserStencilTest::kAlways,
        0xffff,
        GrUserStencilOp::kZeroClipBit,
        GrUserStencilOp::kZeroClipBit,
        0x0000>()
);
static constexpr GrUserStencilSettings gSetStencilClipBit(
    GrUserStencilSettings::StaticInit<
        0x0000,
        GrUserStencilTest::kAlways,
        0xffff,
        GrUserStencilOp::kSetClipBit,
        GrUserStencilOp::kSetClipBit,
        0x0000>()
);

const GrUserStencilSettings* GrStencilSettings::SetClipBitSettings(bool setToInside) {
    return setToInside ? &gSetStencilClipBit : &gZeroStencilClipBit;
}

void GrStencilSettings::genKey(skgpu::KeyBuilder* b, bool includeRefs) const {
    uint32_t flags = 0;
    size_t faceCount = 0;
    uint8_t cw[10];
    uint8_t ccw[10];
    skia_rs_ganesh_core_stencil_settings_gen_key_parts(
            this, includeRefs, &flags, &faceCount, cw, ccw);
    b->addBits(6, flags, "stencilFlags");
    if (faceCount >= 1) {
        b->addBytes(sizeof(Face), cw, "stencilCWFace");
    }
    if (faceCount >= 2) {
        b->addBytes(sizeof(Face), ccw, "stencilCCWFace");
    }
}

// ============================================================================
// 8. GrStyle.cpp
// ============================================================================

static FfiStyleKeyParams pack_style_params(const GrStyle& style) {
    const SkStrokeRec& sr = style.strokeRec();
    return FfiStyleKeyParams{
            style.isDashed(),
            style.pathEffect() != nullptr,
            style.hasNonDashPathEffect(),
            style.isDashed() ? style.dashPhase() : 0.0f,
            style.isDashed() ? style.dashIntervals() : nullptr,
            style.isDashed() ? static_cast<size_t>(style.dashIntervalCnt()) : 0,
            sr.needToApply(),
            static_cast<uint32_t>(sr.getStyle()),
            static_cast<uint32_t>(sr.getCap()),
            static_cast<uint32_t>(sr.getJoin()),
            sr.getMiter(),
            sr.getWidth(),
    };
}

int GrStyle::KeySize(const GrStyle& style, Apply apply, uint32_t flags) {
    FfiStyleKeyParams params = pack_style_params(style);
    return skia_rs_ganesh_core_style_key_size(&params, static_cast<int32_t>(apply), flags);
}

void GrStyle::WriteKey(uint32_t* key, const GrStyle& style, Apply apply, SkScalar scale,
                       uint32_t flags) {
    SkASSERT(key);
    FfiStyleKeyParams params = pack_style_params(style);
    int32_t written = skia_rs_ganesh_core_style_write_key(
            &params, static_cast<int32_t>(apply), scale, flags, key);
    SkASSERT(written >= 0);
    (void)written;
}

void GrStyle::initPathEffect(sk_sp<SkPathEffect> pe) {
    SkASSERT(!fPathEffect);
    SkASSERT(DashType::kNone == fDashInfo.fType);
    SkASSERT(0 == fDashInfo.fIntervals.count());
    if (!pe) {
        return;
    }
    if (auto info = as_PEB(pe)->asADash()) {
        if (skia_rs_ganesh_core_style_should_extract_dash(
                    static_cast<int32_t>(fStrokeRec.getStyle()))) {
            fDashInfo.fType = DashType::kDash;
            fDashInfo.fIntervals.reset(info->fIntervals.size());
            memcpy(fDashInfo.fIntervals.data(), info->fIntervals.data(),
                   info->fIntervals.size_bytes());
            fDashInfo.fPhase = info->fPhase;
            fPathEffect = std::move(pe);
        }
    } else {
        fPathEffect = std::move(pe);
    }
}

bool GrStyle::applyPathEffect(SkPath* dst, SkStrokeRec* strokeRec, const SkPath& src) const {
    if (!fPathEffect) {
        return false;
    }
    SkASSERT(!fPathEffect->needsCTM());
    SkPathBuilder builder;
    if (DashType::kDash == fDashInfo.fType) {
        SkScalar phase = fDashInfo.fPhase;
        SkScalar initialLength;
        size_t initialIndex;
        SkScalar intervalLength;
        SkDashPath::CalcDashParameters(phase, fDashInfo.fIntervals, &initialLength,
                                       &initialIndex, &intervalLength);
        if (!SkDashPath::InternalFilter(&builder, src, strokeRec,
                                        nullptr, fDashInfo.fIntervals,
                                        initialLength, initialIndex, intervalLength, phase,
                                        SkDashPath::StrokeRecApplication::kDisallow)) {
            return false;
        }
    } else if (!fPathEffect->filterPath(&builder, src, strokeRec, nullptr, SkMatrix::I())) {
        return false;
    }
    *dst = builder.detach();
    dst->setIsVolatile(true);
    return true;
}

bool GrStyle::applyPathEffectToPath(SkPath* dst, SkStrokeRec* remainingStroke,
                                    const SkPath& src, SkScalar resScale) const {
    SkASSERT(dst);
    SkStrokeRec strokeRec = fStrokeRec;
    strokeRec.setResScale(resScale);
    if (!this->applyPathEffect(dst, &strokeRec, src)) {
        return false;
    }
    *remainingStroke = strokeRec;
    return true;
}

bool GrStyle::applyToPath(SkPath* dst, SkStrokeRec::InitStyle* style, const SkPath& src,
                          SkScalar resScale) const {
    SkASSERT(style);
    SkASSERT(dst);
    SkStrokeRec strokeRec = fStrokeRec;
    strokeRec.setResScale(resScale);
    const SkPath* pathForStrokeRec = &src;
    bool peApplied = this->applyPathEffect(dst, &strokeRec, src);
    if (peApplied) {
        pathForStrokeRec = dst;
    }
    uint32_t action = skia_rs_ganesh_core_style_decide_apply_to_path(
            fPathEffect != nullptr, peApplied, strokeRec.needToApply(),
            static_cast<int32_t>(strokeRec.getStyle()));
    switch (action) {
        case 1: {
            SkPathBuilder builder;
            if (!strokeRec.applyToPath(&builder, *pathForStrokeRec)) {
                return false;
            }
            *dst = builder.detach();
            dst->setIsVolatile(true);
            *style = SkStrokeRec::kFill_InitStyle;
            return true;
        }
        case 2:
            *style = SkStrokeRec::kFill_InitStyle;
            return true;
        case 3:
            *style = SkStrokeRec::kHairline_InitStyle;
            return true;
        default:
            return false;
    }
}

// ============================================================================
// 9. GrTestUtils.cpp
// ============================================================================

#if defined(GPU_TEST_UTILS)
static_assert(sizeof(SkRandom) == sizeof(FfiSkRandomState));
static_assert(std::is_standard_layout_v<SkRandom>);

static inline FfiSkRandomState load_random_state(const SkRandom* random) {
    FfiSkRandomState st;
    std::memcpy(&st, static_cast<const void*>(random), sizeof(st));
    return st;
}

static inline void store_random_state(SkRandom* random, const FfiSkRandomState& st) {
    std::memcpy(static_cast<void*>(random), &st, sizeof(st));
}

static const SkMatrix& test_matrix(SkRandom* random,
                                   bool includeNonPerspective,
                                   bool includePerspective) {
    static std::array<SkMatrix, 5> gMatrices;
    static bool gOnce;
    if (!gOnce) {
        gOnce = true;
        gMatrices[0].reset();
        gMatrices[1].setTranslate(SkIntToScalar(-100), SkIntToScalar(100));
        gMatrices[2].setRotate(SkIntToScalar(17));
        gMatrices[3].setRotate(SkIntToScalar(185));
        gMatrices[3].postTranslate(SkIntToScalar(66), SkIntToScalar(-33));
        gMatrices[3].postScale(SkIntToScalar(2), SK_ScalarHalf);
        gMatrices[4].setRotate(SkIntToScalar(215));
        gMatrices[4].set(SkMatrix::kMPersp0, 0.00013f);
        gMatrices[4].set(SkMatrix::kMPersp1, -0.000039f);
    }
    FfiSkRandomState st = load_random_state(random);
    size_t idx = skia_rs_ganesh_core_test_select_matrix_index(
            &st, includeNonPerspective, includePerspective);
    store_random_state(random, st);
    return gMatrices[idx];
}

namespace GrTest {

const SkMatrix& TestMatrix(SkRandom* random) { return test_matrix(random, true, true); }

const SkMatrix& TestMatrixPreservesRightAngles(SkRandom* random) {
    static std::array<SkMatrix, 5> gMatrices;
    static bool gOnce;
    if (!gOnce) {
        gOnce = true;
        gMatrices[0].reset();
        gMatrices[1].setTranslate(SkIntToScalar(-100), SkIntToScalar(100));
        gMatrices[2].setScale(SkIntToScalar(17), SkIntToScalar(17));
        gMatrices[3].setScale(SkIntToScalar(-17), SkIntToScalar(-17));
        gMatrices[3].postTranslate(SkIntToScalar(66), SkIntToScalar(-33));
        gMatrices[4].reset();
        gMatrices[4].setScale(SkIntToScalar(-1), SkIntToScalar(-1));
        gMatrices[4].setRotate(47);
        for (size_t i = 0; i < std::size(gMatrices); i++) {
            SkASSERT(gMatrices[i].preservesRightAngles());
        }
    }
    return gMatrices[random->nextULessThan(static_cast<uint32_t>(std::size(gMatrices)))];
}

const SkMatrix& TestMatrixRectStaysRect(SkRandom* random) {
    static std::array<SkMatrix, 6> gMatrices;
    static bool gOnce;
    if (!gOnce) {
        gOnce = true;
        gMatrices[0].reset();
        gMatrices[1].setTranslate(SkIntToScalar(-100), SkIntToScalar(100));
        gMatrices[2].setScale(SkIntToScalar(17), SkIntToScalar(17));
        gMatrices[3].setScale(SkIntToScalar(-17), SkIntToScalar(-17));
        gMatrices[3].postTranslate(SkIntToScalar(66), SkIntToScalar(-33));
        gMatrices[4].setScale(SkIntToScalar(-1), SkIntToScalar(-1));
        gMatrices[5].setRotate(90);
        for (size_t i = 0; i < std::size(gMatrices); i++) {
            SkASSERT(gMatrices[i].rectStaysRect());
        }
    }
    return gMatrices[random->nextULessThan(static_cast<uint32_t>(std::size(gMatrices)))];
}

const SkMatrix& TestMatrixInvertible(SkRandom* random) { return test_matrix(random, true, false); }
const SkMatrix& TestMatrixPerspective(SkRandom* random) { return test_matrix(random, false, true); }

void TestWrapModes(SkRandom* random, SkSpan<GrSamplerState::WrapMode, 2> wrapModes) {
    FfiSkRandomState st = load_random_state(random);
    uint32_t modes[2] = {};
    skia_rs_ganesh_core_test_wrap_modes(&st, modes);
    store_random_state(random, st);
    wrapModes[0] = static_cast<GrSamplerState::WrapMode>(modes[0]);
    wrapModes[1] = static_cast<GrSamplerState::WrapMode>(modes[1]);
}

const SkRect& TestRect(SkRandom* random) {
    static std::array<SkRect, 7> gRects;
    static bool gOnce;
    if (!gOnce) {
        gOnce = true;
        gRects[0] = SkRect::MakeWH(1.f, 1.f);
        gRects[1] = SkRect::MakeWH(1.0f, 256.0f);
        gRects[2] = SkRect::MakeWH(256.0f, 1.0f);
        gRects[3] = SkRectPriv::MakeLargest();
        gRects[4] = SkRect::MakeLTRB(-65535.0f, -65535.0f, 65535.0f, 65535.0f);
        gRects[5] = SkRect::MakeLTRB(-10.0f, -10.0f, 10.0f, 10.0f);
    }
    return gRects[random->nextULessThan(static_cast<uint32_t>(std::size(gRects)))];
}

const SkRect& TestSquare(SkRandom* random) {
    static std::array<SkRect, 2> gRects;
    static bool gOnce;
    if (!gOnce) {
        gOnce = true;
        gRects[0] = SkRect::MakeWH(128.f, 128.f);
        gRects[1] = SkRect::MakeWH(256.0f, 256.0f);
    }
    return gRects[random->nextULessThan(static_cast<uint32_t>(std::size(gRects)))];
}

const SkRRect& TestRRectSimple(SkRandom* random) {
    static std::array<SkRRect, 2> gRRect;
    static bool gOnce;
    if (!gOnce) {
        gOnce = true;
        SkRect rectangle = SkRect::MakeWH(10.f, 20.f);
        gRRect[0].setRectXY(rectangle, 1.f, 1.f);
        gRRect[1].setRectXY(rectangle, 2.0f, 1.0f);
        for (size_t i = 0; i < std::size(gRRect); i++) {
            SkASSERT(gRRect[i].isSimple());
        }
    }
    return gRRect[random->nextULessThan(static_cast<uint32_t>(std::size(gRRect)))];
}

const SkPath& TestPath(SkRandom* random) {
    static std::array<SkPath, 7> gPath;
    static bool gOnce;
    if (!gOnce) {
        gOnce = true;
        gPath[0] = SkPathBuilder().moveTo(0.f, 0.f).lineTo(10.f, 10.f).detach();
        gPath[1] = SkPathBuilder().moveTo(0.f, 0.f).quadTo(10.f, 10.f, 20.f, 20.f).detach();
        gPath[2] = SkPathBuilder().moveTo(0.f, 0.f).conicTo(10.f, 10.f, 20.f, 20.f, 1.f).detach();
        gPath[3] = SkPathBuilder()
                           .moveTo(0.f, 0.f)
                           .cubicTo(10.f, 10.f, 20.f, 20.f, 30.f, 30.f)
                           .detach();
        gPath[4] = SkPathBuilder()
                           .moveTo(0.f, 0.f)
                           .lineTo(10.f, 10.f)
                           .quadTo(10.f, 10.f, 20.f, 20.f)
                           .conicTo(10.f, 10.f, 20.f, 20.f, 1.f)
                           .cubicTo(10.f, 10.f, 20.f, 20.f, 30.f, 30.f)
                           .detach();
        gPath[5] = SkPathBuilder()
                           .moveTo(0.0f, 0.0f)
                           .lineTo(10.0f, 0.0f)
                           .lineTo(10.0f, 10.0f)
                           .lineTo(0.0f, 10.0f)
                           .close()
                           .detach();
        gPath[6] = SkPathBuilder()
                           .moveTo(0.0f, 0.0f)
                           .lineTo(5.0f, 5.0f)
                           .lineTo(10.0f, 0.0f)
                           .lineTo(10.0f, 10.0f)
                           .lineTo(0.0f, 10.0f)
                           .close()
                           .detach();
    }
    return gPath[random->nextULessThan(static_cast<uint32_t>(std::size(gPath)))];
}

const SkPath& TestPathConvex(SkRandom* random) {
    static std::array<SkPath, 3> gPath;
    static bool gOnce;
    if (!gOnce) {
        gOnce = true;
        gPath[0] = SkPath::Polygon(
                {{{-1.5f, -50.0f}, {-1.5f, -50.0f}, {1.5f, -50.0f}, {1.5f, 50.0f}, {-1.5f, 50.0f}}},
                false);
        gPath[1] = SkPath::Polygon(
                {{{-0.025f, -0.025f},
                  {-0.025f, -0.025f},
                  {0.025f, -0.025f},
                  {0.025f, 0.025f},
                  {-0.025f, 0.025f}}},
                false);
        gPath[2] = SkPath::Polygon(
                {{{-10.0f, -50.0f},
                  {-10.0f, -50.0f},
                  {10.0f, -50.0f},
                  {50.0f, 31.0f},
                  {40.0f, 50.0f},
                  {-40.0f, 50.0f},
                  {-50.0f, 31.0f}}},
                false);
        for (size_t i = 0; i < std::size(gPath); i++) {
            SkASSERT(gPath[i].isConvex());
        }
    }
    return gPath[random->nextULessThan(static_cast<uint32_t>(std::size(gPath)))];
}

SkStrokeRec TestStrokeRec(SkRandom* random) {
    FfiSkRandomState st = load_random_state(random);
    FfiRandomStrokeRec p{};
    skia_rs_ganesh_core_test_random_stroke_rec(&st, &p);
    store_random_state(random, st);
    SkStrokeRec rec(static_cast<SkStrokeRec::InitStyle>(p.init_style));
    rec.setStrokeStyle(p.stroke_width, p.stroke_and_fill);
    rec.setStrokeParams(static_cast<SkPaint::Cap>(p.cap),
                        static_cast<SkPaint::Join>(p.join),
                        p.miter_limit);
    return rec;
}

void TestStyle(SkRandom* random, GrStyle* style) {
    FfiSkRandomState st = load_random_state(random);
    FfiRandomStrokeRec p{};
    sk_sp<SkPathEffect> pe;
    skia_rs_ganesh_core_test_random_style(
            &st, &p,
            [](const float* intervals, size_t cnt, float phase, void* ctx) {
                *static_cast<sk_sp<SkPathEffect>*>(ctx) =
                        TestDashPathEffect::Make({intervals, cnt}, phase);
            },
            &pe);
    store_random_state(random, st);
    SkStrokeRec stroke(static_cast<SkStrokeRec::InitStyle>(p.init_style));
    stroke.setStrokeStyle(p.stroke_width, p.stroke_and_fill);
    stroke.setStrokeParams(static_cast<SkPaint::Cap>(p.cap),
                           static_cast<SkPaint::Join>(p.join),
                           p.miter_limit);
    *style = GrStyle(stroke, std::move(pe));
}

TestDashPathEffect::TestDashPathEffect(SkSpan<const SkScalar> intervals, SkScalar phase) {
    fIntervals.reset(intervals.size());
    memcpy(fIntervals.get(), intervals.data(), intervals.size_bytes());
    SkDashPath::CalcDashParameters(phase, fIntervals, &fInitialDashLength,
                                   &fInitialDashIndex, &fIntervalLength, &fPhase);
}

bool TestDashPathEffect::onFilterPath(SkPathBuilder* dst, const SkPath& src, SkStrokeRec* rec,
                                      const SkRect* cullRect, const SkMatrix&) const {
    return SkDashPath::InternalFilter(dst, src, rec, cullRect, fIntervals,
                                      fInitialDashLength, fInitialDashIndex, fIntervalLength,
                                      fPhase);
}

std::optional<SkPathEffectBase::DashInfo> TestDashPathEffect::asADash() const {
    return {{fIntervals, fPhase}};
}

sk_sp<SkColorSpace> TestColorSpace(SkRandom* random) {
    static std::array<SkColorSpace*, 3> gColorSpaces;
    static SkOnce once;
    once([] {
        gColorSpaces[0] = nullptr;
        gColorSpaces[1] = SkColorSpace::MakeSRGB().release();
        gColorSpaces[2] = SkColorSpace::MakeSRGB()->makeColorSpin().release();
    });
    return sk_ref_sp(
            gColorSpaces[random->nextULessThan(static_cast<uint32_t>(std::size(gColorSpaces)))]);
}

sk_sp<GrColorSpaceXform> TestColorXform(SkRandom* random) {
    static std::array<GrColorSpaceXform*, 3> gXforms;
    static SkOnce once;
    once([] {
        sk_sp<SkColorSpace> srgb = SkColorSpace::MakeSRGB();
        sk_sp<SkColorSpace> spin = SkColorSpace::MakeSRGB()->makeColorSpin();
        gXforms[0] = nullptr;
        gXforms[1] = GrColorSpaceXform::Make(
                             srgb.get(), kPremul_SkAlphaType, spin.get(), kPremul_SkAlphaType)
                             .release();
        gXforms[2] = GrColorSpaceXform::Make(
                             spin.get(), kPremul_SkAlphaType, srgb.get(), kPremul_SkAlphaType)
                             .release();
    });
    return sk_ref_sp(gXforms[random->nextULessThan(static_cast<uint32_t>(std::size(gXforms)))]);
}

TestAsFPArgs::TestAsFPArgs(GrProcessorTestData* d)
        : fColorInfoStorage(std::make_unique<GrColorInfo>(
                  GrColorType::kRGBA_8888, kPremul_SkAlphaType, TestColorSpace(d->fRandom)))
        , fArgs(d->surfaceDrawContext(), fColorInfoStorage.get(), fSurfaceProps,
                GrFPArgs::Scope::kDefault) {}

TestAsFPArgs::~TestAsFPArgs() {}

GrColor RandomColor(SkRandom* random) {
    FfiSkRandomState st = load_random_state(random);
    GrColor c = skia_rs_ganesh_core_test_random_color(&st);
    store_random_state(random, st);
    return c;
}

uint8_t RandomCoverage(SkRandom* random) {
    FfiSkRandomState st = load_random_state(random);
    uint8_t cov = skia_rs_ganesh_core_test_random_coverage(&st);
    store_random_state(random, st);
    return cov;
}

}  // namespace GrTest
#endif

// ============================================================================
// 10. SkGr.cpp
// ============================================================================

void GrMakeKeyFromImageID(skgpu::UniqueKey* key, uint32_t imageID, const SkIRect& imageBounds) {
    SkASSERT(key);
    SkASSERT(imageID);
    SkASSERT(!imageBounds.isEmpty());
    static const skgpu::UniqueKey::Domain kImageIDDomain = skgpu::UniqueKey::GenerateDomain();
    skgpu::UniqueKey::Builder builder(key, kImageIDDomain, 5, "Image");
    uint32_t words[5];
    skia_rs_ganesh_core_skgr_image_id_key_words(
            imageID, imageBounds.fLeft, imageBounds.fTop, imageBounds.fRight, imageBounds.fBottom,
            words);
    for (int i = 0; i < 5; ++i) {
        builder[i] = words[i];
    }
}

sk_sp<SkIDChangeListener> GrMakeUniqueKeyInvalidationListener(skgpu::UniqueKey* key,
                                                              uint32_t contextID) {
    class Listener : public SkIDChangeListener {
    public:
        Listener(const skgpu::UniqueKey& key, uint32_t contextUniqueID)
                : fMsg(key, contextUniqueID) {}
        void changed() override {
            SkMessageBus<skgpu::UniqueKeyInvalidatedMessage, uint32_t>::Post(fMsg);
        }
    private:
        skgpu::UniqueKeyInvalidatedMessage fMsg;
    };

    auto listener = sk_make_sp<Listener>(*key, contextID);
    auto invalidateListener = [](const void* ptr, void*) {
        auto l = reinterpret_cast<const sk_sp<Listener>*>(ptr);
        (*l)->markShouldDeregister();
        delete l;
    };
    auto data = SkData::MakeWithProc(new sk_sp<Listener>(listener),
                                     sizeof(sk_sp<Listener>),
                                     invalidateListener,
                                     nullptr);
    SkASSERT(!key->getCustomData());
    key->setCustomData(std::move(data));
    return listener;
}

sk_sp<GrSurfaceProxy> GrCopyBaseMipMapToTextureProxy(GrRecordingContext* ctx,
                                                     sk_sp<GrSurfaceProxy> baseProxy,
                                                     GrSurfaceOrigin origin,
                                                     std::string_view label,
                                                     skgpu::Budgeted budgeted) {
    SkASSERT(baseProxy);
    if (baseProxy->isPromiseProxy()) {
        return nullptr;
    }
    if (!ctx->priv().caps()->isFormatCopyable(baseProxy->backendFormat())) {
        return nullptr;
    }
    auto copy = GrSurfaceProxy::Copy(ctx,
                                     std::move(baseProxy),
                                     origin,
                                     skgpu::Mipmapped::kYes,
                                     SkBackingFit::kExact,
                                     budgeted,
                                     label);
    if (!copy) {
        return nullptr;
    }
    SkASSERT(copy->asTextureProxy());
    return copy;
}

GrSurfaceProxyView GrCopyBaseMipMapToView(GrRecordingContext* context,
                                          GrSurfaceProxyView src,
                                          skgpu::Budgeted budgeted) {
    auto origin = src.origin();
    auto swizzle = src.swizzle();
    auto proxy = src.refProxy();
    return {GrCopyBaseMipMapToTextureProxy(
                    context, proxy, origin, "CopyBaseMipMapToView", budgeted),
            origin,
            swizzle};
}

static skgpu::Mipmapped adjust_mipmapped(skgpu::Mipmapped mipmapped,
                                         const SkBitmap& bitmap,
                                         const GrCaps* caps) {
    bool m = skia_rs_ganesh_core_skgr_adjust_mipmapped(
            mipmapped == skgpu::Mipmapped::kYes, caps->mipmapSupport(),
            bitmap.width(), bitmap.height());
    return m ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;
}

static GrColorType choose_bmp_texture_colortype(const GrCaps* caps, const SkBitmap& bitmap) {
    GrColorType ct = SkColorTypeToGrColorType(bitmap.info().colorType());
    bool valid = caps->getDefaultBackendFormat(ct, GrRenderable::kNo).isValid();
    return static_cast<GrColorType>(skia_rs_ganesh_core_skgr_choose_bmp_colortype(
            static_cast<uint32_t>(ct), valid));
}

static sk_sp<GrTextureProxy> make_bmp_proxy(GrProxyProvider* proxyProvider,
                                            const GrMippedBitmap& orig,
                                            GrColorType ct,
                                            skgpu::Mipmapped mipmapped,
                                            SkBackingFit fit,
                                            skgpu::Budgeted budgeted) {
    std::optional<GrMippedBitmap> bmpToUpload;
    if (ct != SkColorTypeToGrColorType(orig.colorType())) {
        SkColorType skCT = GrColorTypeToSkColorType(ct);
        SkBitmap bitmap = orig.bitmap();
        SkBitmap tmp;
        if (!tmp.tryAllocPixels(bitmap.info().makeColorType(skCT)) ||
            !bitmap.readPixels(tmp.pixmap())) {
            return {};
        }
        tmp.setImmutable();
        bmpToUpload = GrMippedBitmap(tmp, nullptr);
    } else {
        bmpToUpload = orig;
    }
    auto proxy =
            proxyProvider->createProxyFromBitmap(bmpToUpload.value(), mipmapped, fit, budgeted);
    SkASSERT(!proxy || mipmapped == skgpu::Mipmapped::kNo ||
             proxy->mipmapped() == skgpu::Mipmapped::kYes);
    return proxy;
}

std::tuple<GrSurfaceProxyView, GrColorType> GrMakeCachedBitmapProxyView(
        GrRecordingContext* rContext,
        const GrMippedBitmap& bm,
        std::string_view label,
        skgpu::Mipmapped mipmapped) {
    SkBitmap bitmap = bm.bitmap();
    if (!bitmap.peekPixels(nullptr)) {
        return {};
    }

    GrProxyProvider* proxyProvider = rContext->priv().proxyProvider();
    const GrCaps* caps = rContext->priv().caps();

    skgpu::UniqueKey key;
    SkIPoint origin = bitmap.pixelRefOrigin();
    SkIRect subset = SkIRect::MakePtSize(origin, bitmap.dimensions());
    GrMakeKeyFromImageID(&key, bitmap.pixelRef()->getGenerationID(), subset);

    mipmapped = adjust_mipmapped(mipmapped, bitmap, caps);
    GrColorType ct = choose_bmp_texture_colortype(caps, bitmap);

    auto installKey = [&](GrTextureProxy* proxy) {
        auto listener = GrMakeUniqueKeyInvalidationListener(&key, proxyProvider->contextID());
        bitmap.pixelRef()->addGenIDChangeListener(std::move(listener));
        proxyProvider->assignUniqueKeyToProxy(key, proxy);
    };

    sk_sp<GrTextureProxy> proxy = proxyProvider->findOrCreateProxyByUniqueKey(key);
    if (!proxy) {
        proxy = make_bmp_proxy(
                proxyProvider, bm, ct, mipmapped, SkBackingFit::kExact, skgpu::Budgeted::kYes);
        if (!proxy) {
            return {};
        }
        SkASSERT(mipmapped == skgpu::Mipmapped::kNo ||
                 proxy->mipmapped() == skgpu::Mipmapped::kYes);
        installKey(proxy.get());
    }

    skgpu::Swizzle swizzle = caps->getReadSwizzle(proxy->backendFormat(), ct);
    if (mipmapped == skgpu::Mipmapped::kNo || proxy->mipmapped() == skgpu::Mipmapped::kYes) {
        return {{std::move(proxy), kTopLeft_GrSurfaceOrigin, swizzle}, ct};
    }

    auto mippedProxy = GrCopyBaseMipMapToTextureProxy(
            rContext, proxy, kTopLeft_GrSurfaceOrigin, "MakeCachedBitmapProxyView");
    if (!mippedProxy) {
        return {{std::move(proxy), kTopLeft_GrSurfaceOrigin, swizzle}, ct};
    }
    SkASSERT(proxy->getUniqueKey() == key);
    proxyProvider->removeUniqueKeyFromProxy(proxy.get());
    installKey(mippedProxy->asTextureProxy());
    return {{std::move(mippedProxy), kTopLeft_GrSurfaceOrigin, swizzle}, ct};
}

std::tuple<GrSurfaceProxyView, GrColorType> GrMakeUncachedBitmapProxyView(
        GrRecordingContext* rContext,
        const GrMippedBitmap& bitmap,
        skgpu::Mipmapped mipmapped,
        SkBackingFit fit,
        skgpu::Budgeted budgeted) {
    GrProxyProvider* proxyProvider = rContext->priv().proxyProvider();
    const GrCaps* caps = rContext->priv().caps();

    mipmapped = adjust_mipmapped(mipmapped, bitmap.bitmap(), caps);
    GrColorType ct = choose_bmp_texture_colortype(caps, bitmap.bitmap());

    if (auto proxy = make_bmp_proxy(proxyProvider, bitmap, ct, mipmapped, fit, budgeted)) {
        skgpu::Swizzle swizzle = caps->getReadSwizzle(proxy->backendFormat(), ct);
        SkASSERT(mipmapped == skgpu::Mipmapped::kNo ||
                 proxy->mipmapped() == skgpu::Mipmapped::kYes);
        return {{std::move(proxy), kTopLeft_GrSurfaceOrigin, swizzle}, ct};
    }
    return {};
}

SkPMColor4f SkColorToPMColor4f(SkColor c, const GrColorInfo& colorInfo) {
    SkPMColor4f out;
    auto* xform = colorInfo.colorSpaceXformFromSRGB();
    skia_rs_ganesh_core_skgr_color_to_pm4f(
            c, xform ? &xform->steps() : nullptr, eval_skcms_tf, out.vec());
    return out;
}

SkColor4f SkColor4fPrepForDst(SkColor4f color, const GrColorInfo& colorInfo) {
    SkColor4f out;
    auto* xform = colorInfo.colorSpaceXformFromSRGB();
    skia_rs_ganesh_core_skgr_color4f_prep_for_dst(
            color.vec(), xform ? &xform->steps() : nullptr, eval_skcms_tf, out.vec());
    return out;
}

static inline bool blender_requires_shader(const SkBlender* blender) {
    SkASSERT(blender);
    std::optional<SkBlendMode> mode = as_BB(blender)->asBlendMode();
    return skia_rs_ganesh_core_skgr_blender_requires_shader(
            mode.has_value(), mode.has_value() ? static_cast<int32_t>(*mode) : 0);
}

#ifndef SK_IGNORE_GPU_DITHER
static std::unique_ptr<GrFragmentProcessor> make_dither_effect(
        GrRecordingContext* rContext,
        std::unique_ptr<GrFragmentProcessor> inputFP,
        float range,
        const GrCaps* caps) {
    if (!skia_rs_ganesh_core_skgr_should_apply_dither(
                inputFP != nullptr, range, caps->avoidDithering())) {
        return inputFP;
    }

    static const auto gLUT = GrMippedBitmap(skgpu::MakeDitherLUT());
    auto [tex, ct] = GrMakeCachedBitmapProxyView(
            rContext, gLUT, "MakeDitherEffect", skgpu::Mipmapped::kNo);
    if (!tex) {
        return inputFP;
    }
    SkASSERT(ct == GrColorType::kAlpha_8);
    GrSamplerState sampler(GrSamplerState::WrapMode::kRepeat, SkFilterMode::kNearest);
    auto te = GrTextureEffect::Make(
            std::move(tex), kPremul_SkAlphaType, SkMatrix::I(), sampler, *caps);
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForShader, skia_rs_ganesh_core_skgr_dither_sksl());
    return GrSkSLFP::Make(effect, "Dither", nullptr,
                          GrSkSLFP::OptFlags::kPreservesOpaqueInput,
                          "range", range,
                          "inputFP", std::move(inputFP),
                          "table", GrSkSLFP::IgnoreOptFlags(std::move(te)));
}
#endif

static inline bool skpaint_to_grpaint_impl(
        skgpu::ganesh::SurfaceDrawContext* sdc,
        const SkPaint& skPaint,
        const SkMatrix& ctm,
        std::optional<std::unique_ptr<GrFragmentProcessor>> shaderFP,
        SkBlender* primColorBlender,
        GrPaint* grPaint) {
    const GrColorInfo& dstColorInfo = sdc->colorInfo();
    const SkSurfaceProps& surfaceProps = sdc->surfaceProps();
    SkColor4f origColor = SkColor4fPrepForDst(skPaint.getColor4f(), dstColorInfo);

    GrFPArgs fpArgs(sdc, &dstColorInfo, surfaceProps, GrFPArgs::Scope::kDefault);

    std::unique_ptr<GrFragmentProcessor> paintFP;
    const bool gpProvidesShader = shaderFP.has_value() && !*shaderFP;
    if (!primColorBlender || blender_requires_shader(primColorBlender)) {
        if (shaderFP.has_value()) {
            paintFP = std::move(*shaderFP);
        } else {
            if (const SkShaderBase* shader = as_SB(skPaint.getShader())) {
                paintFP = GrFragmentProcessors::Make(shader, fpArgs, ctm);
                if (paintFP == nullptr) {
                    return false;
                }
            }
        }
    }

    bool applyColorFilterToPaintColor = false;
    if (paintFP) {
        if (primColorBlender) {
            SkPMColor4f shaderInput = origColor.makeOpaque().premul();
            paintFP = GrFragmentProcessor::OverrideInput(std::move(paintFP), shaderInput);
            paintFP = GrFragmentProcessors::Make(
                    as_BB(primColorBlender), std::move(paintFP), nullptr, fpArgs);
            if (!paintFP) {
                return false;
            }
            float paintAlpha = skPaint.getColor4f().fA;
            if (1.0f != paintAlpha) {
                paintFP = GrFragmentProcessor::ModulateRGBA(
                        std::move(paintFP), {paintAlpha, paintAlpha, paintAlpha, paintAlpha});
            }
        } else {
            float paintAlpha = skPaint.getColor4f().fA;
            if (paintAlpha != 1.0f) {
                paintFP = GrFragmentProcessor::ApplyPaintAlpha(std::move(paintFP));
                grPaint->setColor4f({origColor.fR, origColor.fG, origColor.fB, origColor.fA});
            } else {
                paintFP = GrFragmentProcessor::DisableCoverageAsAlpha(std::move(paintFP));
                grPaint->setColor4f(origColor.premul());
            }
        }
    } else {
        if (primColorBlender) {
            grPaint->setColor4f(SK_PMColor4fWHITE);
            if (blender_requires_shader(primColorBlender)) {
                paintFP = GrFragmentProcessor::MakeColor(origColor.makeOpaque().premul());
                paintFP = GrFragmentProcessors::Make(
                        as_BB(primColorBlender), std::move(paintFP), nullptr, fpArgs);
                if (!paintFP) {
                    return false;
                }
            }
            float paintAlpha = skPaint.getColor4f().fA;
            if (paintAlpha != 1.0f) {
                paintFP = GrFragmentProcessor::ModulateRGBA(
                        std::move(paintFP), {paintAlpha, paintAlpha, paintAlpha, paintAlpha});
            }
        } else {
            grPaint->setColor4f(origColor.premul());
            applyColorFilterToPaintColor = !gpProvidesShader;
        }
    }

    SkColorFilter* colorFilter = skPaint.getColorFilter();
    if (colorFilter) {
        if (applyColorFilterToPaintColor) {
            SkColorSpace* dstCS = dstColorInfo.colorSpace();
            grPaint->setColor4f(colorFilter->filterColor4f(origColor, dstCS, dstCS).premul());
        } else {
            auto [success, fp] = GrFragmentProcessors::Make(
                    sdc, colorFilter, std::move(paintFP), dstColorInfo, surfaceProps);
            if (!success) {
                return false;
            }
            paintFP = std::move(fp);
        }
    }

    if (auto maskFilter = skPaint.getMaskFilter()) {
        if (auto mfFP = GrFragmentProcessors::Make(maskFilter, fpArgs, ctm)) {
            grPaint->setCoverageFragmentProcessor(std::move(mfFP));
        }
    }

#ifndef SK_IGNORE_GPU_DITHER
    SkColorType ct = GrColorTypeToSkColorType(dstColorInfo.colorType());
    if (paintFP != nullptr &&
        (surfaceProps.isAlwaysDither() || SkPaintPriv::ShouldDither(skPaint, ct))) {
        float ditherRange = skgpu::DitherRangeForConfig(ct);
        GrRecordingContext* context = sdc->recordingContext();
        paintFP = make_dither_effect(
                context, std::move(paintFP), ditherRange, context->priv().caps());
    }
#endif

    if (auto bm = skPaint.asBlendMode()) {
        SkASSERT(!grPaint->getXPFactory());
        if (bm.value() != SkBlendMode::kSrcOver) {
            grPaint->setXPFactory(GrXPFactory::FromBlendMode(bm.value()));
        }
    } else {
        paintFP = GrFragmentProcessors::Make(as_BB(skPaint.getBlender()),
                                             std::move(paintFP),
                                             GrFragmentProcessor::SurfaceColor(),
                                             fpArgs);
        if (!paintFP) {
            return false;
        }
        grPaint->setXPFactory(GrXPFactory::FromBlendMode(SkBlendMode::kSrc));
    }

    if (skia_rs_ganesh_core_skgr_needs_manual_clamp(
                static_cast<uint32_t>(dstColorInfo.colorType()))) {
        if (paintFP != nullptr) {
            paintFP = GrFragmentProcessor::ClampOutput(std::move(paintFP));
        } else {
            auto color = grPaint->getColor4f();
            SkPMColor4f clamped;
            skia_rs_ganesh_core_skgr_clamp_pm4f(color.vec(), clamped.vec());
            grPaint->setColor4f(clamped);
        }
    }

    if (paintFP) {
        grPaint->setColorFragmentProcessor(std::move(paintFP));
    }
    return true;
}

bool SkPaintToGrPaint(skgpu::ganesh::SurfaceDrawContext* sdc,
                      const SkPaint& skPaint,
                      const SkMatrix& ctm,
                      GrPaint* grPaint) {
    return skpaint_to_grpaint_impl(sdc, skPaint, ctm, std::nullopt, nullptr, grPaint);
}

bool SkPaintToGrPaintReplaceShader(skgpu::ganesh::SurfaceDrawContext* sdc,
                                   const SkPaint& skPaint,
                                   const SkMatrix& ctm,
                                   std::unique_ptr<GrFragmentProcessor> shaderFP,
                                   GrPaint* grPaint) {
    return skpaint_to_grpaint_impl(sdc, skPaint, ctm, std::move(shaderFP), nullptr, grPaint);
}

bool SkPaintToGrPaintWithBlend(skgpu::ganesh::SurfaceDrawContext* sdc,
                               const SkPaint& skPaint,
                               const SkMatrix& ctm,
                               SkBlender* primColorBlender,
                               GrPaint* grPaint) {
    return skpaint_to_grpaint_impl(sdc, skPaint, ctm, std::nullopt, primColorBlender, grPaint);
}
