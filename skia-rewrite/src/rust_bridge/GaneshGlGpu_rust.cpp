/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.17 (`skia-rs-ganesh-gl-gpu`) — GPU, OpsRenderPass & DirectContext:
//   - src/gpu/ganesh/gl/GrGLDirectContext.cpp
//   - src/gpu/ganesh/gl/GrGLOpsRenderPass.cpp
//   - src/gpu/ganesh/gl/GrGLGpu.cpp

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
#include "src/core/SkLRUCache.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkScopeExit.h"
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
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLProgram.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <functional>
#include <memory>
#include <string>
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

namespace skgpu {
class MutableTextureState;
}

using namespace skia_private;

namespace {

struct SkiaRsIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct SkiaRsNativeRect {
    int32_t x;
    int32_t y;
    int32_t width;
    int32_t height;
};
static_assert(sizeof(SkiaRsNativeRect) == sizeof(GrNativeRect));

struct SkiaRsBindBuffersPlan {
    bool bind_instance_now;
    bool bind_vertex_now;
};

struct SkiaRsRebaseVertexPlan {
    bool need_rebind;
    int32_t effective_base_vertex;
};

struct SkiaRsDrawIndexedPlan {
    bool rebind_vertex_buffer;
    uint32_t method;
};

struct SkiaRsDrawInstancedFlags {
    bool can_use_base_vertex;
    bool can_use_base_instance;
    int32_t effective_base_vertex;
};

struct SkiaRsResetContextPlan {
    bool reset_misc;
    bool disable_desktop_legacy_state;
    bool disable_color_table;
    bool disable_polygon_offset_fill;
    bool enable_vertex_program_point_size;
    bool enable_fetch_per_sample;
    bool enable_multisample;
    bool reset_msaa_state;
    bool reset_texture_bindings;
    bool reset_blend;
    bool reset_view;
    bool reset_stencil;
    bool reset_vertex;
    bool reset_render_target;
    bool create_complete_fbo;
    bool reset_unpack_row_length;
    bool reset_pack_row_length;
    bool reset_pack_reverse_row_order;
    bool reset_program;
};

struct SkiaRsCachedBlendState {
    uint8_t equation;
    uint8_t src_coeff;
    uint8_t dst_coeff;
    float const_color[4];
    bool const_color_valid;
    uint8_t enabled;
};

struct SkiaRsBlendFlushPlan {
    bool call_disable_blend;
    bool call_enable_blend;
    bool call_blend_equation;
    uint32_t gl_blend_equation;
    bool call_blend_func;
    uint32_t gl_src_coeff;
    uint32_t gl_dst_coeff;
    bool call_blend_color;
    float blend_color[4];
    bool write_color;
    SkiaRsCachedBlendState next_state;
};

struct SkiaRsClearColorPlan {
    bool need_update;
    float rgba[4];
};

struct SkiaRsTriStateTogglePlan {
    bool need_call;
    bool enable;
    uint8_t next_state;
};

struct SkiaRsNativeRectUpdatePlan {
    bool need_call;
    SkiaRsNativeRect native_rect;
};

struct SkiaRsSamplerOverriddenState {
    uint32_t min_filter;
    uint32_t mag_filter;
    uint32_t wrap_s;
    uint32_t wrap_t;
    float min_lod;
    float max_lod;
    float max_aniso;
    bool border_color_invalid;
};

struct SkiaRsNonsamplerState {
    int32_t base_mipmap_level;
    int32_t max_mipmap_level;
    bool swizzle_is_rgba;
};

struct SkiaRsBindTextureParamsPlan {
    uint32_t effective_mipmap_mode;
    bool use_sampler_object;
    bool set_min_filter_workaround_with_sampler_obj;
    bool set_mag_filter;
    bool set_min_filter;
    bool set_min_lod;
    bool set_max_lod;
    bool set_wrap_s;
    bool set_wrap_t;
    bool set_border_color;
    bool set_max_aniso;
    bool record_sampler_state;
    SkiaRsSamplerOverriddenState new_sampler_state;
    bool set_swizzle_rgba_desktop;
    bool set_swizzle_rgba_gles;
    bool set_base_mipmap_level;
    bool set_max_mipmap_level;
    SkiaRsNonsamplerState new_nonsampler_state;
};

struct SkiaRsBeginCommandBufferPlan {
    bool start_tiling;
    SkiaRsNativeRect tiling_bounds;
    uint32_t tiling_preserve_mask;
    bool clear_color;
    bool clear_stencil;
    uint32_t clear_mask;
};

struct SkiaRsEndCommandBufferPlan {
    uint32_t invalidate_fb_type;
    int32_t discard_count;
    uint32_t discard_attachments[2];
    bool end_tiling;
    uint32_t tiling_preserve_mask;
};

struct SkiaRsClearStencilClipPlan {
    uint32_t stencil_mask;
    int32_t clear_value;
};

struct SkiaRsResolveFboPlan {
    bool use_apple_resolve;
    bool invalidate_read_buffer;
    bool read_buffer_is_msaa;
    uint32_t invalidate_fb_type;
    uint32_t discard_attachment;
};

struct SkiaRsPrepareToDrawPlan {
    bool toggle_cull_face;
    uint32_t gl_primitive_type;
};

struct SkiaRsCopySurfacePlan {
    uint32_t steps[4];
    size_t count;
};

struct SkiaRsCopyAsDrawXforms {
    float pos_xform[4];
    float tex_coord_xform[4];
};

struct SkiaRsUploadRowLengthPlan {
    bool set_unpack_row_length;
    int32_t row_length;
};

struct SkiaRsDeleteFboWorkaroundPlan {
    bool flush_queries;
    bool unbind_attachments;
    bool rebind_zero_first;
    bool clear_bound_draw_fbo;
};

struct SkiaRsSubmitToGpuPlan {
    bool finish_and_call_all_callbacks;
    bool flush_and_check_callbacks;
    bool clear_errors_and_check_oom;
};

struct SkiaRsManualMipmapPostLevels {
    int32_t base_mipmap_level;
    bool update_max_mipmap_level;
    int32_t max_mipmap_level;
};

inline SkiaRsIRect to_rs_irect(const SkIRect& r) {
    return SkiaRsIRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline SkIRect from_rs_irect(const SkiaRsIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline SkiaRsNativeRect to_rs_native_rect(const GrNativeRect& r) {
    return SkiaRsNativeRect{r.fX, r.fY, r.fWidth, r.fHeight};
}

inline GrNativeRect from_rs_native_rect(const SkiaRsNativeRect& r) {
    return GrNativeRect{r.x, r.y, r.width, r.height};
}

}  // namespace

extern "C" {
uint32_t skia_rs_ganesh_gl_gpu_plan_msaa_rb_storage(uint32_t ms_fbo_type);
uint32_t skia_rs_ganesh_gl_gpu_buffer_target_enum(uint32_t buffer_type,
                                                  uint32_t transfer_buffer_type);

SkiaRsNativeRect skia_rs_ganesh_gl_gpu_dmsaa_load_store_bounds(int32_t origin,
                                                               int32_t rt_width,
                                                               int32_t rt_height,
                                                               SkiaRsIRect content_bounds,
                                                               bool resolves_must_be_full_size);
uint32_t skia_rs_ganesh_gl_gpu_plan_begin_dmsaa_load(bool use_multisample_fbo,
                                                     uint32_t color_load_op,
                                                     bool has_dynamic_msaa_attachment,
                                                     bool can_resolve_single_to_msaa);
bool skia_rs_ganesh_gl_gpu_should_end_dmsaa_resolve(bool use_multisample_fbo,
                                                    uint32_t color_store_op,
                                                    bool has_dynamic_msaa_attachment);
SkiaRsIRect skia_rs_ganesh_gl_gpu_compute_pipeline_bounds(int32_t rt_width,
                                                          int32_t rt_height,
                                                          bool has_dst_read_bounds,
                                                          SkiaRsIRect dst_read_bounds);
SkiaRsBindBuffersPlan skia_rs_ganesh_gl_gpu_plan_bind_buffers(bool base_vertex_base_instance_support,
                                                              bool draw_arrays_base_vertex_is_broken,
                                                              bool has_index_buffer,
                                                              bool has_instance_buffer,
                                                              bool instance_buffer_is_cpu,
                                                              bool has_vertex_buffer,
                                                              bool vertex_buffer_is_cpu);
SkiaRsRebaseVertexPlan skia_rs_ganesh_gl_gpu_plan_rebase_vertex_for_draw_arrays(
        bool has_vertex_buffer,
        bool vertex_buffer_is_cpu,
        bool draw_arrays_base_vertex_is_broken,
        int32_t base_vertex);
size_t skia_rs_ganesh_gl_gpu_compute_index_buffer_address(bool has_index_buffer,
                                                          bool index_buffer_is_cpu,
                                                          size_t cpu_data_addr,
                                                          int32_t base_index);
size_t skia_rs_ganesh_gl_gpu_compute_indirect_buffer_address(bool is_cpu_buffer,
                                                             size_t cpu_data_addr,
                                                             size_t offset);
SkiaRsDrawIndexedPlan skia_rs_ganesh_gl_gpu_plan_draw_indexed(bool base_vertex_base_instance_support,
                                                              bool has_vertex_buffer,
                                                              bool vertex_buffer_is_cpu,
                                                              int32_t base_vertex,
                                                              bool draw_range_elements_support);
SkiaRsDrawInstancedFlags skia_rs_ganesh_gl_gpu_plan_draw_instanced_flags(
        bool base_vertex_base_instance_support,
        bool has_vertex_buffer,
        bool vertex_buffer_is_cpu,
        bool has_instance_buffer,
        bool instance_buffer_is_cpu,
        int32_t base_vertex);
uint32_t skia_rs_ganesh_gl_gpu_plan_indirect_draw_strategy(uint32_t multi_draw_type,
                                                           int32_t draw_count);
size_t skia_rs_ganesh_gl_gpu_unpack_indirect_arrays_batch(const GrDrawIndirectCommand* cmds,
                                                          size_t count,
                                                          int32_t* firsts,
                                                          int32_t* counts,
                                                          int32_t* instance_counts,
                                                          uint32_t* base_instances);
size_t skia_rs_ganesh_gl_gpu_unpack_indexed_indirect_batch(const GrDrawIndexedIndirectCommand* cmds,
                                                           size_t count,
                                                           bool has_index_buffer,
                                                           bool index_buffer_is_cpu,
                                                           size_t cpu_index_addr,
                                                           int32_t* counts,
                                                           size_t* indices_addrs,
                                                           int32_t* instance_counts,
                                                           int32_t* base_vertices,
                                                           uint32_t* base_instances);

uint32_t skia_rs_ganesh_gl_gpu_random_oom_filter_error(uint32_t current_error, uint32_t rand_u32);
int32_t skia_rs_ganesh_gl_gpu_target_to_binding_index(uint32_t target);
uint32_t skia_rs_ganesh_gl_gpu_filter_to_gl_mag_filter(uint32_t filter);
uint32_t skia_rs_ganesh_gl_gpu_filter_to_gl_min_filter(uint32_t filter, uint32_t mm);
uint32_t skia_rs_ganesh_gl_gpu_wrap_mode_to_gl_wrap(uint32_t wrap);
uint32_t skia_rs_ganesh_gl_gpu_stencil_op_to_gl(uint8_t op);

SkiaRsResetContextPlan skia_rs_ganesh_gl_gpu_plan_reset_context(
        uint32_t reset_bits,
        uint32_t gl_standard,
        bool is_core_profile,
        bool imaging_support,
        bool fb_fetch_requires_enable_per_sample,
        bool client_can_disable_multisample,
        bool ensure_prev_fbo_not_deleted,
        bool tried_create_complete_fbo,
        bool write_pixels_row_bytes_support,
        bool transfer_pixels_to_row_bytes_support,
        bool read_pixels_row_bytes_support,
        bool pack_flip_y_support);
SkiaRsBlendFlushPlan skia_rs_ganesh_gl_gpu_plan_blend_and_color_write(
        const SkiaRsCachedBlendState* current,
        uint8_t equation,
        uint8_t src_coeff,
        uint8_t dst_coeff,
        const float* blend_constant,
        bool writes_color,
        uint16_t write_swizzle_key,
        bool never_disable_color_writes,
        uint32_t vendor,
        bool must_reset_blend_func_between_dual_source_and_disable);
SkiaRsClearColorPlan skia_rs_ganesh_gl_gpu_plan_clear_color(const float* cached,
                                                            const float* desired,
                                                            bool clear_to_boundary_values_is_broken);
SkiaRsTriStateTogglePlan skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(uint8_t current,
                                                                     bool desired_enable);
SkiaRsNativeRectUpdatePlan skia_rs_ganesh_gl_gpu_plan_native_rect_update(SkiaRsNativeRect cached,
                                                                         SkiaRsIRect rect,
                                                                         int32_t rt_height,
                                                                         int32_t origin);
size_t skia_rs_ganesh_gl_gpu_convert_window_rects(int32_t origin,
                                                  int32_t rt_height,
                                                  const SkiaRsIRect* rects,
                                                  size_t count,
                                                  SkiaRsNativeRect* out_native);
uint32_t skia_rs_ganesh_gl_gpu_window_rects_mode_to_gl(bool is_exclusive);
bool skia_rs_ganesh_gl_gpu_plan_bind_texture_params(
        uint32_t filter,
        uint32_t mipmap_mode,
        uint32_t wrap_x,
        uint32_t wrap_y,
        int32_t requested_max_aniso,
        bool mipmap_support,
        bool tex_has_mipmaps,
        int32_t tex_max_mipmap_level,
        bool tex_is_external,
        uint64_t param_reset_timestamp,
        uint64_t gpu_reset_timestamp,
        bool use_sampler_objects,
        bool must_set_any_tex_param_to_enable_mipmapping,
        bool mipmap_lod_control_support,
        bool clamp_to_border_support,
        bool aniso_support,
        float max_texture_max_anisotropy,
        bool texture_swizzle_support,
        uint32_t gl_standard,
        bool mipmap_level_control_support,
        bool dont_set_base_or_max_level_for_external,
        const SkiaRsSamplerOverriddenState* old_sampler,
        const SkiaRsNonsamplerState* old_nonsampler,
        SkiaRsBindTextureParamsPlan* out_plan);
SkiaRsBeginCommandBufferPlan skia_rs_ganesh_gl_gpu_plan_begin_command_buffer(
        bool tiled_rendering_support,
        int32_t origin,
        int32_t rt_height,
        SkiaRsIRect bounds,
        uint32_t color_load_op,
        uint32_t stencil_load_op,
        uint32_t stencil_store_op);
SkiaRsEndCommandBufferPlan skia_rs_ganesh_gl_gpu_plan_end_command_buffer(
        uint32_t invalidate_fb_type,
        bool tiled_rendering_support,
        bool is_fbo0,
        uint32_t color_store_op,
        uint32_t stencil_load_op,
        uint32_t stencil_store_op);
SkiaRsClearStencilClipPlan skia_rs_ganesh_gl_gpu_plan_clear_stencil_clip(int32_t stencil_bit_count,
                                                                         bool inside_stencil_mask);
SkiaRsResolveFboPlan skia_rs_ganesh_gl_gpu_plan_resolve_render_fbos(
        uint32_t ms_fbo_type,
        uint32_t invalidate_fb_type,
        uint8_t resolve_direction,
        bool invalidate_read_buffer_after_blit,
        bool read_fbo_is_fbo0);
SkiaRsPrepareToDrawPlan skia_rs_ganesh_gl_gpu_plan_prepare_to_draw(uint8_t prim_type,
                                                                   bool last_prim_valid,
                                                                   uint8_t last_prim_type,
                                                                   bool requires_cull_face_toggle);
SkiaRsCopySurfacePlan skia_rs_ganesh_gl_gpu_plan_copy_surface(bool dst_is_rt,
                                                              bool scaling_copy,
                                                              bool can_copy_as_draw,
                                                              bool can_copy_tex_sub_image,
                                                              bool can_blit_framebuffer);
bool skia_rs_ganesh_gl_gpu_rt_has_msaa_render_buffer(int32_t num_samples,
                                                     bool uses_msaa_render_buffers,
                                                     bool is_msaa_fbo0);
SkiaRsCopyAsDrawXforms skia_rs_ganesh_gl_gpu_compute_copy_as_draw_xforms(int32_t dst_w,
                                                                         int32_t dst_h,
                                                                         SkiaRsIRect dst_rect,
                                                                         int32_t src_w,
                                                                         int32_t src_h,
                                                                         SkiaRsIRect src_rect,
                                                                         bool src_is_rectangle_tex);
int32_t skia_rs_ganesh_gl_gpu_texture_to_copy_program_idx(uint32_t texture_type);
void skia_rs_ganesh_gl_gpu_compute_mipmap_texcoord_xform(int32_t width,
                                                         int32_t height,
                                                         float* out_xform);
void skia_rs_ganesh_gl_gpu_copy_program_sksl_body(bool is_fragment,
                                                  const uint8_t** out_ptr,
                                                  size_t* out_len);
void skia_rs_ganesh_gl_gpu_mipmap_program_sksl_body(int32_t prog_idx,
                                                    bool is_fragment,
                                                    const uint8_t** out_ptr,
                                                    size_t* out_len);
int32_t skia_rs_ganesh_gl_gpu_mipmap_program_num_taps(int32_t prog_idx);
bool skia_rs_ganesh_gl_gpu_validate_backend_texture(bool has_info,
                                                    uint32_t tex_id,
                                                    uint32_t raw_format,
                                                    uint32_t gl_format,
                                                    uint32_t target,
                                                    bool is_protected,
                                                    bool supports_protected,
                                                    bool external_texture_support,
                                                    bool rectangle_texture_support,
                                                    bool skip_rect_support_check,
                                                    bool compressed_only);
uint32_t skia_rs_ganesh_gl_gpu_plan_create_texture_target(uint32_t texture_type,
                                                          int32_t mip_level_count,
                                                          bool rectangle_texture_support);
uint32_t skia_rs_ganesh_gl_gpu_plan_create_texture_clear_strategy(
        uint32_t level_clear_mask,
        bool clear_texture_support,
        bool can_format_be_fbo_color_attachment,
        bool perform_color_clears_as_draws);
uint32_t skia_rs_ganesh_gl_gpu_plan_create_rt_msaa_mode(uint32_t gl_format,
                                                        int32_t sample_count,
                                                        uint32_t ms_fbo_type,
                                                        bool uses_implicit_msaa_resolve);
SkiaRsUploadRowLengthPlan skia_rs_ganesh_gl_gpu_plan_upload_tex_row_length(
        bool write_pixels_row_bytes_support,
        size_t row_bytes,
        size_t trim_row_bytes,
        size_t bpp,
        bool restore_gl_row_length);
int32_t skia_rs_ganesh_gl_gpu_compute_read_pixels_row_width(int32_t rect_width,
                                                            size_t row_bytes,
                                                            size_t bpp);
bool skia_rs_ganesh_gl_gpu_should_unbind_xfer_buffer(uint32_t transfer_buffer_type,
                                                     bool buffer_zero_known_bound);
uint32_t skia_rs_ganesh_gl_gpu_complete_fbo_rb_format(bool rgba8_renderable);
SkiaRsDeleteFboWorkaroundPlan skia_rs_ganesh_gl_gpu_plan_delete_fbo_workarounds(
        uint32_t fbo_id,
        uint32_t bound_draw_fbo,
        bool has_unflushed_queries,
        bool flush_queries_before_delete,
        bool unbind_attachments_on_bound_delete,
        bool ensure_prev_fbo_not_deleted);
SkiaRsSubmitToGpuPlan skia_rs_ganesh_gl_gpu_plan_submit_to_gpu(bool sync_cpu,
                                                               bool has_finish_callbacks,
                                                               bool fence_sync_support,
                                                               bool skip_error_checks);
bool skia_rs_ganesh_gl_gpu_sync_object_wait_signaled(uint32_t wait_result);
bool skia_rs_ganesh_gl_gpu_should_read_timer_query_result(uint32_t available,
                                                          uint32_t timer_query_type,
                                                          int32_t disjoint);
bool skia_rs_ganesh_gl_gpu_should_use_sync_for_query_flush(uint32_t fence_type);
uint32_t skia_rs_ganesh_gl_gpu_plan_testing_rt_storage(int32_t sample_cnt,
                                                       bool uses_msaa_render_buffers,
                                                       uint32_t format,
                                                       uint32_t bgra8_rb_internal_format);
SkiaRsManualMipmapPostLevels skia_rs_ganesh_gl_gpu_plan_manual_mipmap_post_levels(
        int32_t level_count, uint32_t regen_type);
}  // extern "C"

// ============================================================================
// 1. GrGLDirectContext (`src/gpu/ganesh/gl/GrGLDirectContext.cpp`)
// ============================================================================

namespace GrDirectContexts {

sk_sp<GrDirectContext> MakeGL(sk_sp<const GrGLInterface> glInterface) {
    GrContextOptions defaultOptions;
    return MakeGL(std::move(glInterface), defaultOptions);
}

#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
sk_sp<GrDirectContext> MakeGL(const GrContextOptions& options) { return MakeGL(nullptr, options); }

sk_sp<GrDirectContext> MakeGL() {
    GrContextOptions defaultOptions;
    return MakeGL(nullptr, defaultOptions);
}
#endif

#if defined(GPU_TEST_UTILS)
// Non-static to match original GrGLDirectContext.cpp symbol table.
GrGLFunction<GrGLGetErrorFn> make_get_error_with_random_oom(GrGLFunction<GrGLGetErrorFn> original) {
    struct GetErrorContext {
        SkRandom fRandom;
        GrGLFunction<GrGLGetErrorFn> fGetError;
    };

    auto errorContext = new GetErrorContext;
#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
    __lsan_ignore_object(errorContext);
#endif
    errorContext->fGetError = original;

    return GrGLFunction<GrGLGetErrorFn>([errorContext]() {
        GrGLenum error = errorContext->fGetError();
        if (error == GR_GL_NO_ERROR) {
            error = skia_rs_ganesh_gl_gpu_random_oom_filter_error(error,
                                                                  errorContext->fRandom.nextU());
        }
        return error;
    });
}
#endif

sk_sp<GrDirectContext> MakeGL(sk_sp<const GrGLInterface> glInterface,
                              const GrContextOptions& options) {
#if defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
    SkASSERT(glInterface);
#endif
    auto direct = GrDirectContextPriv::Make(
            GrBackendApi::kOpenGL,
            options,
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
    if (!GrDirectContextPriv::Init(direct)) {
        return nullptr;
    }
    return direct;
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
// 2. GrGLOpsRenderPass (`src/gpu/ganesh/gl/GrGLOpsRenderPass.cpp`)
// ============================================================================

#define PASS_GL_CALL(X) GR_GL_CALL(fGpu->glInterface(), X)

void GrGLOpsRenderPass::set(GrRenderTarget* rt,
                            bool useMSAASurface,
                            const SkIRect& contentBounds,
                            GrSurfaceOrigin origin,
                            const LoadAndStoreInfo& colorInfo,
                            const StencilLoadAndStoreInfo& stencilInfo) {
    SkASSERT(fGpu);
    SkASSERT(!fRenderTarget);
    SkASSERT(fGpu == rt->getContext()->priv().getGpu());

    this->INHERITED::set(rt, origin);
    fUseMultisampleFBO = useMSAASurface;
    fContentBounds = contentBounds;
    fColorLoadAndStoreInfo = colorInfo;
    fStencilLoadAndStoreInfo = stencilInfo;
}

GrNativeRect GrGLOpsRenderPass::dmsaaLoadStoreBounds() const {
    return from_rs_native_rect(skia_rs_ganesh_gl_gpu_dmsaa_load_store_bounds(
            static_cast<int32_t>(fOrigin),
            fRenderTarget->width(),
            fRenderTarget->height(),
            to_rs_irect(fContentBounds),
            fGpu->glCaps().framebufferResolvesMustBeFullSize()));
}

void GrGLOpsRenderPass::onBegin() {
    auto glRT = static_cast<GrGLRenderTarget*>(fRenderTarget);
    uint32_t action = skia_rs_ganesh_gl_gpu_plan_begin_dmsaa_load(
            fUseMultisampleFBO,
            static_cast<uint32_t>(fColorLoadAndStoreInfo.fLoadOp),
            glRT->hasDynamicMSAAAttachment(),
            fGpu->glCaps().canResolveSingleToMSAA());
    if (action == 1) {
        fGpu->resolveRenderFBOs(glRT,
                                this->dmsaaLoadStoreBounds().asSkIRect(),
                                GrGLGpu::ResolveDirection::kSingleToMSAA);
    } else if (action == 2) {
        fGpu->drawSingleIntoMSAAFBO(glRT, this->dmsaaLoadStoreBounds().asSkIRect());
    }

    fGpu->beginCommandBuffer(glRT,
                             fUseMultisampleFBO,
                             fContentBounds,
                             fOrigin,
                             fColorLoadAndStoreInfo,
                             fStencilLoadAndStoreInfo);
}

void GrGLOpsRenderPass::onEnd() {
    auto glRT = static_cast<GrGLRenderTarget*>(fRenderTarget);
    fGpu->endCommandBuffer(
            glRT, fUseMultisampleFBO, fColorLoadAndStoreInfo, fStencilLoadAndStoreInfo);

    if (skia_rs_ganesh_gl_gpu_should_end_dmsaa_resolve(
                fUseMultisampleFBO,
                static_cast<uint32_t>(fColorLoadAndStoreInfo.fStoreOp),
                glRT->hasDynamicMSAAAttachment())) {
        fGpu->resolveRenderFBOs(glRT,
                                this->dmsaaLoadStoreBounds().asSkIRect(),
                                GrGLGpu::ResolveDirection::kMSAAToSingle,
                                /*invalidateReadBufferAfterBlit=*/true);
    }
}

bool GrGLOpsRenderPass::onBindPipeline(const GrProgramInfo& programInfo, const SkRect& drawBounds) {
    fPrimitiveType = programInfo.primitiveType();
    if (!fGpu->flushGLState(fRenderTarget, fUseMultisampleFBO, programInfo)) {
        return false;
    }

    const GrPipeline& pipeline = programInfo.pipeline();
    SkiaRsIRect dstRead =
            pipeline.hasDstReadBounds() ? to_rs_irect(pipeline.dstReadBounds()) : SkiaRsIRect{0, 0, 0, 0};
    fCurrentPipelineBounds = from_rs_irect(skia_rs_ganesh_gl_gpu_compute_pipeline_bounds(
            fRenderTarget->width(), fRenderTarget->height(), pipeline.hasDstReadBounds(), dstRead));
    if (!pipeline.isScissorTestEnabled()) {
        GrScissorState scissorState(fRenderTarget->dimensions());
        scissorState.set(fCurrentPipelineBounds);
        fGpu->flushScissor(scissorState, fRenderTarget->height(), fOrigin);
    }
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

#ifdef SK_DEBUG
    fDidBindInstanceBuffer = false;
    fDidBindVertexBuffer = false;
#endif

    int numAttribs = program->numVertexAttributes() + program->numInstanceAttributes();
    fAttribArrayState = fGpu->bindInternalVertexArray(indexBuffer.get(), numAttribs, primitiveRestart);

    SkiaRsBindBuffersPlan plan = skia_rs_ganesh_gl_gpu_plan_bind_buffers(
            fGpu->glCaps().baseVertexBaseInstanceSupport(),
            fGpu->glCaps().drawArraysBaseVertexIsBroken(),
            indexBuffer != nullptr,
            instanceBuffer != nullptr,
            instanceBuffer ? instanceBuffer->isCpuBuffer() : false,
            vertexBuffer != nullptr,
            vertexBuffer ? vertexBuffer->isCpuBuffer() : false);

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
    bool hasIdx = fActiveIndexBuffer != nullptr;
    bool isCpu = hasIdx && fActiveIndexBuffer->isCpuBuffer();
    size_t cpuAddr =
            isCpu ? reinterpret_cast<uintptr_t>(
                            static_cast<const GrCpuBuffer*>(fActiveIndexBuffer.get())->data())
                  : 0;
    return reinterpret_cast<const void*>(
            skia_rs_ganesh_gl_gpu_compute_index_buffer_address(hasIdx, isCpu, cpuAddr, baseIndex));
}

void GrGLOpsRenderPass::bindInstanceBuffer(const GrBuffer* instanceBuffer, int baseInstance) {
    GrGLProgram* program = fGpu->currentProgram();
    SkASSERT(program);
    if (int instanceStride = program->instanceStride()) {
        SkASSERT(instanceBuffer);
        SkASSERT(instanceBuffer->isCpuBuffer() ||
                 !static_cast<const GrGpuBuffer*>(instanceBuffer)->isMapped());
        size_t bufferOffset = baseInstance * static_cast<size_t>(instanceStride);
        int attribIdx = program->numVertexAttributes();
        for (int i = 0; i < program->numInstanceAttributes(); ++i, ++attribIdx) {
            const auto& attrib = program->instanceAttribute(i);
            static constexpr int kDivisor = 1;
            fAttribArrayState->set(fGpu,
                                   attrib.fLocation,
                                   instanceBuffer,
                                   attrib.fCPUType,
                                   attrib.fGPUType,
                                   instanceStride,
                                   bufferOffset + attrib.fOffset,
                                   kDivisor);
        }
    }
}

void GrGLOpsRenderPass::bindVertexBuffer(const GrBuffer* vertexBuffer, int baseVertex) {
    GrGLProgram* program = fGpu->currentProgram();
    SkASSERT(program);
    if (int vertexStride = program->vertexStride()) {
        SkASSERT(vertexBuffer);
        SkASSERT(vertexBuffer->isCpuBuffer() ||
                 !static_cast<const GrGpuBuffer*>(vertexBuffer)->isMapped());
        size_t bufferOffset = baseVertex * static_cast<size_t>(vertexStride);
        for (int i = 0; i < program->numVertexAttributes(); ++i) {
            const auto& attrib = program->vertexAttribute(i);
            static constexpr int kDivisor = 0;
            fAttribArrayState->set(fGpu,
                                   attrib.fLocation,
                                   vertexBuffer,
                                   attrib.fCPUType,
                                   attrib.fGPUType,
                                   vertexStride,
                                   bufferOffset + attrib.fOffset,
                                   kDivisor);
        }
    }
}

int GrGLOpsRenderPass::rebaseVertexBufferForDrawArrays(int baseVertex) {
    SkiaRsRebaseVertexPlan plan = skia_rs_ganesh_gl_gpu_plan_rebase_vertex_for_draw_arrays(
            fActiveVertexBuffer != nullptr,
            fActiveVertexBuffer ? fActiveVertexBuffer->isCpuBuffer() : false,
            fGpu->glCaps().drawArraysBaseVertexIsBroken(),
            baseVertex);
    SkASSERT(fDidBindVertexBuffer != plan.need_rebind);
    if (plan.need_rebind) {
        this->bindVertexBuffer(fActiveVertexBuffer.get(), baseVertex);
    }
    return plan.effective_base_vertex;
}

void GrGLOpsRenderPass::onDraw(int vertexCount, int baseVertex) {
    baseVertex = this->rebaseVertexBufferForDrawArrays(baseVertex);
    GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
    PASS_GL_CALL(DrawArrays(glPrimType, baseVertex, vertexCount));
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onDrawIndexed(int indexCount,
                                      int baseIndex,
                                      uint16_t minIndexValue,
                                      uint16_t maxIndexValue,
                                      int baseVertex) {
    GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
    SkiaRsDrawIndexedPlan plan = skia_rs_ganesh_gl_gpu_plan_draw_indexed(
            fGpu->glCaps().baseVertexBaseInstanceSupport(),
            fActiveVertexBuffer != nullptr,
            fActiveVertexBuffer ? fActiveVertexBuffer->isCpuBuffer() : false,
            baseVertex,
            fGpu->glCaps().drawRangeElementsSupport());
    if (plan.rebind_vertex_buffer) {
        SkASSERT(!fDidBindVertexBuffer);
        this->bindVertexBuffer(fActiveVertexBuffer.get(), baseVertex);
    } else {
        SkASSERT(fGpu->glCaps().drawInstancedSupport());
        SkASSERT(fDidBindVertexBuffer);
    }

    if (plan.method == 0) {
        PASS_GL_CALL(DrawElementsInstancedBaseVertexBaseInstance(
                glPrimType,
                indexCount,
                GR_GL_UNSIGNED_SHORT,
                this->offsetForBaseIndex(baseIndex),
                1,
                baseVertex,
                0));
    } else if (plan.method == 1) {
        PASS_GL_CALL(DrawRangeElements(glPrimType,
                                       minIndexValue,
                                       maxIndexValue,
                                       indexCount,
                                       GR_GL_UNSIGNED_SHORT,
                                       this->offsetForBaseIndex(baseIndex)));
    } else {
        PASS_GL_CALL(DrawElements(glPrimType,
                                  indexCount,
                                  GR_GL_UNSIGNED_SHORT,
                                  this->offsetForBaseIndex(baseIndex)));
    }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onDrawInstanced(int instanceCount,
                                        int baseInstance,
                                        int vertexCount,
                                        int baseVertex) {
    baseVertex = this->rebaseVertexBufferForDrawArrays(baseVertex);
    SkiaRsDrawInstancedFlags flags = skia_rs_ganesh_gl_gpu_plan_draw_instanced_flags(
            fGpu->glCaps().baseVertexBaseInstanceSupport(),
            fActiveVertexBuffer != nullptr,
            fActiveVertexBuffer ? fActiveVertexBuffer->isCpuBuffer() : false,
            fActiveInstanceBuffer != nullptr,
            fActiveInstanceBuffer ? fActiveInstanceBuffer->isCpuBuffer() : false,
            baseVertex);
    int maxInstances = fGpu->glCaps().maxInstancesPerDrawWithoutCrashing(instanceCount);
    for (int i = 0; i < instanceCount; i += maxInstances) {
        GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
        int instanceCountForDraw = std::min(instanceCount - i, maxInstances);
        int baseInstanceForDraw = baseInstance + i;
        if (flags.can_use_base_instance) {
            SkASSERT(fDidBindInstanceBuffer);
            PASS_GL_CALL(DrawArraysInstancedBaseInstance(
                    glPrimType, baseVertex, vertexCount, instanceCountForDraw, baseInstanceForDraw));
        } else {
            SkASSERT(!fDidBindInstanceBuffer);
            this->bindInstanceBuffer(fActiveInstanceBuffer.get(), baseInstanceForDraw);
            PASS_GL_CALL(
                    DrawArraysInstanced(glPrimType, baseVertex, vertexCount, instanceCountForDraw));
        }
    }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onDrawIndexedInstanced(int indexCount,
                                               int baseIndex,
                                               int instanceCount,
                                               int baseInstance,
                                               int baseVertex) {
    SkiaRsDrawInstancedFlags flags = skia_rs_ganesh_gl_gpu_plan_draw_instanced_flags(
            fGpu->glCaps().baseVertexBaseInstanceSupport(),
            fActiveVertexBuffer != nullptr,
            fActiveVertexBuffer ? fActiveVertexBuffer->isCpuBuffer() : false,
            fActiveInstanceBuffer != nullptr,
            fActiveInstanceBuffer ? fActiveInstanceBuffer->isCpuBuffer() : false,
            baseVertex);
    if (!flags.can_use_base_vertex) {
        SkASSERT(!fDidBindVertexBuffer);
        this->bindVertexBuffer(fActiveVertexBuffer.get(), baseVertex);
        baseVertex = flags.effective_base_vertex;
    } else {
        SkASSERT(fDidBindVertexBuffer);
    }
    int maxInstances = fGpu->glCaps().maxInstancesPerDrawWithoutCrashing(instanceCount);
    for (int i = 0; i < instanceCount; i += maxInstances) {
        GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
        int instanceCountForDraw = std::min(instanceCount - i, maxInstances);
        int baseInstanceForDraw = baseInstance + i;
        if (flags.can_use_base_instance) {
            SkASSERT(fDidBindInstanceBuffer);
            PASS_GL_CALL(DrawElementsInstancedBaseVertexBaseInstance(
                    glPrimType,
                    indexCount,
                    GR_GL_UNSIGNED_SHORT,
                    this->offsetForBaseIndex(baseIndex),
                    instanceCountForDraw,
                    baseVertex,
                    baseInstanceForDraw));
        } else {
            SkASSERT(!fDidBindInstanceBuffer);
            this->bindInstanceBuffer(fActiveInstanceBuffer.get(), baseInstanceForDraw);
            if (baseVertex != 0) {
                PASS_GL_CALL(DrawElementsInstancedBaseVertexBaseInstance(
                        glPrimType,
                        indexCount,
                        GR_GL_UNSIGNED_SHORT,
                        this->offsetForBaseIndex(baseIndex),
                        instanceCountForDraw,
                        baseVertex,
                        0));
            } else {
                PASS_GL_CALL(DrawElementsInstanced(glPrimType,
                                                   indexCount,
                                                   GR_GL_UNSIGNED_SHORT,
                                                   this->offsetForBaseIndex(baseIndex),
                                                   instanceCountForDraw));
            }
        }
    }
    fGpu->didDrawTo(fRenderTarget);
}

static const void* buffer_offset_to_gl_address(const GrBuffer* drawIndirectBuffer, size_t offset) {
    bool isCpu = drawIndirectBuffer->isCpuBuffer();
    size_t cpuAddr =
            isCpu ? reinterpret_cast<uintptr_t>(
                            static_cast<const GrCpuBuffer*>(drawIndirectBuffer)->data())
                  : 0;
    return reinterpret_cast<const void*>(
            skia_rs_ganesh_gl_gpu_compute_indirect_buffer_address(isCpu, cpuAddr, offset));
}

void GrGLOpsRenderPass::onDrawIndirect(const GrBuffer* drawIndirectBuffer,
                                       size_t offset,
                                       int drawCount) {
    SkASSERT(fGpu->caps()->nativeDrawIndirectSupport());
    SkASSERT(fGpu->glCaps().baseVertexBaseInstanceSupport());
    SkASSERT(fDidBindVertexBuffer || fGpu->glCaps().drawArraysBaseVertexIsBroken());

    if (fGpu->glCaps().drawArraysBaseVertexIsBroken()) {
        this->bindVertexBuffer(fActiveVertexBuffer.get(), 0);
    }

    uint32_t strategy = skia_rs_ganesh_gl_gpu_plan_indirect_draw_strategy(
            static_cast<uint32_t>(fGpu->glCaps().multiDrawType()), drawCount);
    if (strategy == 0) {
        this->multiDrawArraysANGLEOrWebGL(drawIndirectBuffer, offset, drawCount);
        return;
    }

    fGpu->bindBuffer(GrGpuBufferType::kDrawIndirect, drawIndirectBuffer);

    if (strategy == 1) {
        GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
        PASS_GL_CALL(MultiDrawArraysIndirect(glPrimType,
                                             buffer_offset_to_gl_address(drawIndirectBuffer, offset),
                                             drawCount,
                                             sizeof(GrDrawIndirectCommand)));
        return;
    }

    for (int i = 0; i < drawCount; ++i) {
        GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
        PASS_GL_CALL(
                DrawArraysIndirect(glPrimType, buffer_offset_to_gl_address(drawIndirectBuffer, offset)));
        offset += sizeof(GrDrawIndirectCommand);
    }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::multiDrawArraysANGLEOrWebGL(const GrBuffer* drawIndirectBuffer,
                                                    size_t offset,
                                                    int drawCount) {
    SkASSERT(fGpu->glCaps().multiDrawType() == GrGLCaps::MultiDrawType::kANGLEOrWebGL);
    SkASSERT(drawIndirectBuffer->isCpuBuffer());

    constexpr static int kMaxDrawCountPerBatch = 128;
    GrGLint fFirsts[kMaxDrawCountPerBatch];
    GrGLsizei fCounts[kMaxDrawCountPerBatch];
    GrGLsizei fInstanceCounts[kMaxDrawCountPerBatch];
    GrGLuint fBaseInstances[kMaxDrawCountPerBatch];

    GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
    auto* cpuBuffer = static_cast<const GrCpuBuffer*>(drawIndirectBuffer);
    auto* cmds = reinterpret_cast<const GrDrawIndirectCommand*>(cpuBuffer->data() + offset);

    while (drawCount > 0) {
        int countInBatch = static_cast<int>(skia_rs_ganesh_gl_gpu_unpack_indirect_arrays_batch(
                cmds,
                static_cast<size_t>(drawCount),
                fFirsts,
                fCounts,
                fInstanceCounts,
                fBaseInstances));
        if (countInBatch == 1) {
            PASS_GL_CALL(DrawArraysInstancedBaseInstance(
                    glPrimType, fFirsts[0], fCounts[0], fInstanceCounts[0], fBaseInstances[0]));
        } else {
            PASS_GL_CALL(MultiDrawArraysInstancedBaseInstance(
                    glPrimType, fFirsts, fCounts, fInstanceCounts, fBaseInstances, countInBatch));
        }
        drawCount -= countInBatch;
        cmds += countInBatch;
    }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onDrawIndexedIndirect(const GrBuffer* drawIndirectBuffer,
                                              size_t offset,
                                              int drawCount) {
    SkASSERT(fGpu->caps()->nativeDrawIndirectSupport());
    SkASSERT(!fGpu->caps()->nativeDrawIndexedIndirectIsBroken());
    SkASSERT(fGpu->glCaps().baseVertexBaseInstanceSupport());
    SkASSERT(fDidBindVertexBuffer);

    uint32_t strategy = skia_rs_ganesh_gl_gpu_plan_indirect_draw_strategy(
            static_cast<uint32_t>(fGpu->glCaps().multiDrawType()), drawCount);
    if (strategy == 0) {
        this->multiDrawElementsANGLEOrWebGL(drawIndirectBuffer, offset, drawCount);
        return;
    }

    fGpu->bindBuffer(GrGpuBufferType::kDrawIndirect, drawIndirectBuffer);

    if (strategy == 1) {
        GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
        PASS_GL_CALL(MultiDrawElementsIndirect(
                glPrimType,
                GR_GL_UNSIGNED_SHORT,
                buffer_offset_to_gl_address(drawIndirectBuffer, offset),
                drawCount,
                sizeof(GrDrawIndexedIndirectCommand)));
        return;
    }

    for (int i = 0; i < drawCount; ++i) {
        GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
        PASS_GL_CALL(DrawElementsIndirect(glPrimType,
                                          GR_GL_UNSIGNED_SHORT,
                                          buffer_offset_to_gl_address(drawIndirectBuffer, offset)));
        offset += sizeof(GrDrawIndexedIndirectCommand);
    }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::multiDrawElementsANGLEOrWebGL(const GrBuffer* drawIndirectBuffer,
                                                      size_t offset,
                                                      int drawCount) {
    SkASSERT(fGpu->glCaps().multiDrawType() == GrGLCaps::MultiDrawType::kANGLEOrWebGL);
    SkASSERT(drawIndirectBuffer->isCpuBuffer());

    constexpr static int kMaxDrawCountPerBatch = 128;
    GrGLint fCounts[kMaxDrawCountPerBatch];
    size_t fIndicesAddrs[kMaxDrawCountPerBatch];
    const void* fIndices[kMaxDrawCountPerBatch];
    GrGLsizei fInstanceCounts[kMaxDrawCountPerBatch];
    GrGLint fBaseVertices[kMaxDrawCountPerBatch];
    GrGLuint fBaseInstances[kMaxDrawCountPerBatch];

    GrGLenum glPrimType = fGpu->prepareToDraw(fPrimitiveType);
    auto* cpuBuffer = static_cast<const GrCpuBuffer*>(drawIndirectBuffer);
    auto* cmds = reinterpret_cast<const GrDrawIndexedIndirectCommand*>(cpuBuffer->data() + offset);
    bool hasIdx = fActiveIndexBuffer != nullptr;
    bool idxIsCpu = hasIdx && fActiveIndexBuffer->isCpuBuffer();
    size_t cpuIdxAddr =
            idxIsCpu ? reinterpret_cast<uintptr_t>(
                               static_cast<const GrCpuBuffer*>(fActiveIndexBuffer.get())->data())
                     : 0;

    while (drawCount > 0) {
        int countInBatch = static_cast<int>(skia_rs_ganesh_gl_gpu_unpack_indexed_indirect_batch(
                cmds,
                static_cast<size_t>(drawCount),
                hasIdx,
                idxIsCpu,
                cpuIdxAddr,
                fCounts,
                fIndicesAddrs,
                fInstanceCounts,
                fBaseVertices,
                fBaseInstances));
        for (int i = 0; i < countInBatch; ++i) {
            fIndices[i] = reinterpret_cast<const void*>(fIndicesAddrs[i]);
        }
        if (countInBatch == 1) {
            PASS_GL_CALL(DrawElementsInstancedBaseVertexBaseInstance(glPrimType,
                                                                     fCounts[0],
                                                                     GR_GL_UNSIGNED_SHORT,
                                                                     fIndices[0],
                                                                     fInstanceCounts[0],
                                                                     fBaseVertices[0],
                                                                     fBaseInstances[0]));
        } else {
            PASS_GL_CALL(MultiDrawElementsInstancedBaseVertexBaseInstance(glPrimType,
                                                                          fCounts,
                                                                          GR_GL_UNSIGNED_SHORT,
                                                                          fIndices,
                                                                          fInstanceCounts,
                                                                          fBaseVertices,
                                                                          fBaseInstances,
                                                                          countInBatch));
        }
        drawCount -= countInBatch;
        cmds += countInBatch;
    }
    fGpu->didDrawTo(fRenderTarget);
}

void GrGLOpsRenderPass::onClear(const GrScissorState& scissor, std::array<float, 4> color) {
    fGpu->clear(scissor, color, fRenderTarget, fUseMultisampleFBO, fOrigin);
}

void GrGLOpsRenderPass::onClearStencilClip(const GrScissorState& scissor, bool insideStencilMask) {
    fGpu->clearStencilClip(scissor, insideStencilMask, fRenderTarget, fUseMultisampleFBO, fOrigin);
}

#undef PASS_GL_CALL

// ============================================================================
// 3. GrGLGpu (`src/gpu/ganesh/gl/GrGLGpu.cpp`)
// ============================================================================

#define GL_CALL(X) GR_GL_CALL(this->glInterface(), X)
#define GL_CALL_RET(RET, X) GR_GL_CALL_RET(this->glInterface(), RET, X)

#define GL_ALLOC_CALL(call)                                   \
    [&] {                                                     \
        if (this->glCaps().skipErrorChecks()) {               \
            GR_GL_CALL(this->glInterface(), call);            \
            return static_cast<GrGLenum>(GR_GL_NO_ERROR);     \
        } else {                                              \
            this->clearErrorsAndCheckForOOM();                \
            GR_GL_CALL_NOERRCHECK(this->glInterface(), call); \
            return this->getErrorAndCheckForOOM();            \
        }                                                     \
    }()

static int gl_target_to_binding_index(GrGLenum target) {
    int32_t idx = skia_rs_ganesh_gl_gpu_target_to_binding_index(target);
    if (idx < 0) {
        SK_ABORT("Unexpected GL texture target.");
    }
    return idx;
}

GrGpuResource::UniqueID GrGLGpu::TextureUnitBindings::boundID(GrGLenum target) const {
    return fTargetBindings[gl_target_to_binding_index(target)].fBoundResourceID;
}

bool GrGLGpu::TextureUnitBindings::hasBeenModified(GrGLenum target) const {
    return fTargetBindings[gl_target_to_binding_index(target)].fHasBeenModified;
}

void GrGLGpu::TextureUnitBindings::setBoundID(GrGLenum target, GrGpuResource::UniqueID resourceID) {
    int targetIndex = gl_target_to_binding_index(target);
    fTargetBindings[targetIndex].fBoundResourceID = resourceID;
    fTargetBindings[targetIndex].fHasBeenModified = true;
}

void GrGLGpu::TextureUnitBindings::invalidateForScratchUse(GrGLenum target) {
    this->setBoundID(target, GrGpuResource::UniqueID());
}

void GrGLGpu::TextureUnitBindings::invalidateAllTargets(bool markUnmodified) {
    for (auto& targetBinding : fTargetBindings) {
        targetBinding.fBoundResourceID.makeInvalid();
        if (markUnmodified) {
            targetBinding.fHasBeenModified = false;
        }
    }
}

static GrGLenum filter_to_gl_mag_filter(GrSamplerState::Filter filter) {
    return skia_rs_ganesh_gl_gpu_filter_to_gl_mag_filter(static_cast<uint32_t>(filter));
}

static GrGLenum filter_to_gl_min_filter(GrSamplerState::Filter filter,
                                        GrSamplerState::MipmapMode mm) {
    return skia_rs_ganesh_gl_gpu_filter_to_gl_min_filter(static_cast<uint32_t>(filter),
                                                         static_cast<uint32_t>(mm));
}

static inline GrGLenum wrap_mode_to_gl_wrap(GrSamplerState::WrapMode wrapMode, const GrCaps& caps) {
    SkASSERT(wrapMode != GrSamplerState::WrapMode::kClampToBorder || caps.clampToBorderSupport());
    return skia_rs_ganesh_gl_gpu_wrap_mode_to_gl_wrap(static_cast<uint32_t>(wrapMode));
}

static void cleanup_program(GrGLGpu* gpu,
                            GrGLuint* programID,
                            GrGLuint* vshader,
                            GrGLuint* fshader) {
    const GrGLInterface* gli = gpu->glInterface();
    if (programID) {
        GR_GL_CALL(gli, DeleteProgram(*programID));
        *programID = 0;
    }
    if (vshader) {
        GR_GL_CALL(gli, DeleteShader(*vshader));
        *vshader = 0;
    }
    if (fshader) {
        GR_GL_CALL(gli, DeleteShader(*fshader));
        *fshader = 0;
    }
}

class GrGLGpu::SamplerObjectCache {
public:
    SamplerObjectCache(GrGLGpu* gpu) : fGpu(gpu) {
        fNumTextureUnits = fGpu->glCaps().shaderCaps()->fMaxFragmentSamplers;
        fTextureUnitStates = std::make_unique<UnitState[]>(fNumTextureUnits);
    }

    ~SamplerObjectCache() {
        if (!fNumTextureUnits) {
            return;
        }
    }

    void bindSampler(int unitIdx, GrSamplerState state) {
        if (unitIdx >= fNumTextureUnits) {
            return;
        }
        uint32_t key = state.asKey(/*anisoIsOrthogonal=*/true);
        const Sampler* sampler = fSamplers.find(key);
        if (!sampler) {
            GrGLuint s;
            GR_GL_CALL(fGpu->glInterface(), GenSamplers(1, &s));
            if (!s) {
                return;
            }
            sampler = fSamplers.insert(key, Sampler(s, fGpu->glInterface()));
            GrGLenum minFilter = filter_to_gl_min_filter(state.filter(), state.mipmapMode());
            GrGLenum magFilter = filter_to_gl_mag_filter(state.filter());
            GrGLenum wrapX = wrap_mode_to_gl_wrap(state.wrapModeX(), fGpu->glCaps());
            GrGLenum wrapY = wrap_mode_to_gl_wrap(state.wrapModeY(), fGpu->glCaps());
            GR_GL_CALL(fGpu->glInterface(), SamplerParameteri(s, GR_GL_TEXTURE_MIN_FILTER, minFilter));
            GR_GL_CALL(fGpu->glInterface(), SamplerParameteri(s, GR_GL_TEXTURE_MAG_FILTER, magFilter));
            GR_GL_CALL(fGpu->glInterface(), SamplerParameteri(s, GR_GL_TEXTURE_WRAP_S, wrapX));
            GR_GL_CALL(fGpu->glInterface(), SamplerParameteri(s, GR_GL_TEXTURE_WRAP_T, wrapY));
            SkASSERT(fGpu->glCaps().anisoSupport() || !state.isAniso());
            if (fGpu->glCaps().anisoSupport()) {
                float maxAniso = std::min(static_cast<GrGLfloat>(state.maxAniso()),
                                          fGpu->glCaps().maxTextureMaxAnisotropy());
                GR_GL_CALL(fGpu->glInterface(),
                           SamplerParameterf(s, GR_GL_TEXTURE_MAX_ANISOTROPY, maxAniso));
            }
        }
        SkASSERT(sampler && sampler->id());
        if (!fTextureUnitStates[unitIdx].fKnown ||
            fTextureUnitStates[unitIdx].fSamplerIDIfKnown != sampler->id()) {
            GR_GL_CALL(fGpu->glInterface(), BindSampler(unitIdx, sampler->id()));
            fTextureUnitStates[unitIdx].fSamplerIDIfKnown = sampler->id();
            fTextureUnitStates[unitIdx].fKnown = true;
        }
    }

    void unbindSampler(int unitIdx) {
        if (!fTextureUnitStates[unitIdx].fKnown ||
            fTextureUnitStates[unitIdx].fSamplerIDIfKnown != 0) {
            GR_GL_CALL(fGpu->glInterface(), BindSampler(unitIdx, 0));
            fTextureUnitStates[unitIdx].fSamplerIDIfKnown = 0;
            fTextureUnitStates[unitIdx].fKnown = true;
        }
    }

    void invalidateBindings() {
        std::fill_n(fTextureUnitStates.get(), fNumTextureUnits, UnitState{});
    }

    void abandon() {
        fSamplers.foreach([](const uint32_t*, Sampler* sampler) { sampler->abandon(); });
        fTextureUnitStates.reset();
        fNumTextureUnits = 0;
    }

    void release() {
        if (!fNumTextureUnits) {
            return;
        }
        fSamplers.reset();
        std::fill_n(fTextureUnitStates.get(), fNumTextureUnits, UnitState{});
    }

private:
    class Sampler {
    public:
        Sampler() = default;
        Sampler(const Sampler&) = delete;

        Sampler(Sampler&& that) {
            fID = that.fID;
            fInterface = that.fInterface;
            that.fID = 0;
        }

        Sampler(GrGLuint id, const GrGLInterface* interface) : fID(id), fInterface(interface) {}

        ~Sampler() {
            if (fID) {
                GR_GL_CALL(fInterface, DeleteSamplers(1, &fID));
            }
        }

        GrGLuint id() const { return fID; }
        void abandon() { fID = 0; }

    private:
        GrGLuint fID = 0;
        const GrGLInterface* fInterface = nullptr;
    };

    struct UnitState {
        bool fKnown = false;
        GrGLuint fSamplerIDIfKnown = 0;
    };

    static constexpr int kMaxSamplers = 32;

    SkLRUCache<uint32_t, Sampler> fSamplers{kMaxSamplers};
    std::unique_ptr<UnitState[]> fTextureUnitStates;
    GrGLGpu* fGpu;
    int fNumTextureUnits;
};

std::unique_ptr<GrGpu> GrGLGpu::Make(sk_sp<const GrGLInterface> interface,
                                     const GrContextOptions& options,
                                     GrDirectContext* direct) {
#if !defined(SK_DISABLE_LEGACY_GL_MAKE_NATIVE_INTERFACE)
    if (!interface) {
        interface = GrGLMakeNativeInterface();
        if (!interface) {
            return nullptr;
        }
    }
#else
    if (!interface) {
        return nullptr;
    }
#endif
    auto glContext = GrGLContext::Make(std::move(interface), options);
    if (!glContext) {
        return nullptr;
    }
    return std::unique_ptr<GrGpu>(new GrGLGpu(std::move(glContext), direct));
}

GrGLGpu::GrGLGpu(std::unique_ptr<GrGLContext> ctx, GrDirectContext* dContext)
        : GrGpu(dContext)
        , fGLContext(std::move(ctx))
        , fProgramCache(new ProgramCache(dContext->priv().options().fRuntimeProgramCacheSize))
        , fHWProgramID(0)
        , fTempSrcFBOID(0)
        , fTempDstFBOID(0)
        , fStencilClearFBOID(0)
        , fFinishCallbacks(this) {
    SkASSERT(fGLContext);
    this->clearErrorsAndCheckForOOM();
    this->checkAndResetOOMed();

    this->initCaps(sk_ref_sp(fGLContext->caps()));
    fHWTextureUnitBindings.reset(this->numTextureUnits());

    uint32_t xferType = static_cast<uint32_t>(this->glCaps().transferBufferType());
    this->hwBufferState(GrGpuBufferType::kVertex)->fGLTarget =
            skia_rs_ganesh_gl_gpu_buffer_target_enum(
                    static_cast<uint32_t>(GrGpuBufferType::kVertex), xferType);
    this->hwBufferState(GrGpuBufferType::kIndex)->fGLTarget =
            skia_rs_ganesh_gl_gpu_buffer_target_enum(static_cast<uint32_t>(GrGpuBufferType::kIndex),
                                                     xferType);
    this->hwBufferState(GrGpuBufferType::kDrawIndirect)->fGLTarget =
            skia_rs_ganesh_gl_gpu_buffer_target_enum(
                    static_cast<uint32_t>(GrGpuBufferType::kDrawIndirect), xferType);
    this->hwBufferState(GrGpuBufferType::kXferCpuToGpu)->fGLTarget =
            skia_rs_ganesh_gl_gpu_buffer_target_enum(
                    static_cast<uint32_t>(GrGpuBufferType::kXferCpuToGpu), xferType);
    this->hwBufferState(GrGpuBufferType::kXferGpuToCpu)->fGLTarget =
            skia_rs_ganesh_gl_gpu_buffer_target_enum(
                    static_cast<uint32_t>(GrGpuBufferType::kXferGpuToCpu), xferType);
    for (int i = 0; i < kGrGpuBufferTypeCount; ++i) {
        fHWBufferState[i].invalidate();
    }

    if (this->glCaps().useSamplerObjects()) {
        fSamplerObjectCache = std::make_unique<SamplerObjectCache>(this);
    }
}

GrGLGpu::~GrGLGpu() {
    fCopyProgramArrayBuffer.reset();
    fMipmapProgramArrayBuffer.reset();
    if (fProgramCache) {
        fProgramCache->reset();
    }

    fHWProgram.reset();
    if (fHWProgramID) {
        GL_CALL(UseProgram(0));
    }

    if (fTempSrcFBOID) {
        this->deleteFramebuffer(fTempSrcFBOID);
    }
    if (fTempDstFBOID) {
        this->deleteFramebuffer(fTempDstFBOID);
    }
    if (fStencilClearFBOID) {
        this->deleteFramebuffer(fStencilClearFBOID);
    }

    for (auto& prog : fCopyPrograms) {
        if (prog.fProgram) {
            GL_CALL(DeleteProgram(prog.fProgram));
        }
    }

    for (auto& prog : fMipmapPrograms) {
        if (prog.fProgram) {
            GL_CALL(DeleteProgram(prog.fProgram));
        }
    }

    fSamplerObjectCache.reset();
    fFinishCallbacks.callAll(true);
}

void GrGLGpu::disconnect(DisconnectType type) {
    INHERITED::disconnect(type);
    if (DisconnectType::kCleanup == type) {
        if (fHWProgramID) {
            GL_CALL(UseProgram(0));
        }
        if (fTempSrcFBOID) {
            this->deleteFramebuffer(fTempSrcFBOID);
        }
        if (fTempDstFBOID) {
            this->deleteFramebuffer(fTempDstFBOID);
        }
        if (fStencilClearFBOID) {
            this->deleteFramebuffer(fStencilClearFBOID);
        }
        for (auto& prog : fCopyPrograms) {
            if (prog.fProgram) {
                GL_CALL(DeleteProgram(prog.fProgram));
            }
        }
        for (auto& prog : fMipmapPrograms) {
            if (prog.fProgram) {
                GL_CALL(DeleteProgram(prog.fProgram));
            }
        }
        if (fSamplerObjectCache) {
            fSamplerObjectCache->release();
        }
    } else {
        if (fProgramCache) {
            fProgramCache->abandon();
        }
        if (fSamplerObjectCache) {
            fSamplerObjectCache->abandon();
        }
    }

    fHWProgram.reset();
    fProgramCache->reset();
    fProgramCache.reset();

    fHWProgramID = 0;
    fTempSrcFBOID = 0;
    fTempDstFBOID = 0;
    fStencilClearFBOID = 0;
    fCopyProgramArrayBuffer.reset();
    for (auto& prog : fCopyPrograms) {
        prog.fProgram = 0;
    }
    fMipmapProgramArrayBuffer.reset();
    for (auto& prog : fMipmapPrograms) {
        prog.fProgram = 0;
    }

    fFinishCallbacks.callAll(/*doDelete=*/DisconnectType::kCleanup == type);
}

GrThreadSafePipelineBuilder* GrGLGpu::pipelineBuilder() { return fProgramCache.get(); }

sk_sp<GrThreadSafePipelineBuilder> GrGLGpu::refPipelineBuilder() { return fProgramCache; }

void GrGLGpu::onResetContext(uint32_t resetBits) {
    SkiaRsResetContextPlan plan = skia_rs_ganesh_gl_gpu_plan_reset_context(
            resetBits,
            static_cast<uint32_t>(this->glStandard()),
            this->glCaps().isCoreProfile(),
            this->glCaps().imagingSupport(),
            this->glCaps().fbFetchRequiresEnablePerSample(),
            this->glCaps().clientCanDisableMultisample(),
            this->caps()->workarounds().ensure_previous_framebuffer_not_deleted,
            fTriedToCreateCompleteFBO,
            this->caps()->writePixelsRowBytesSupport(),
            this->caps()->transferPixelsToRowBytesSupport(),
            this->glCaps().readPixelsRowBytesSupport(),
            this->glCaps().packFlipYSupport());

    if (plan.reset_misc) {
        GL_CALL(Disable(GR_GL_DEPTH_TEST));
        GL_CALL(DepthMask(GR_GL_FALSE));
        GL_CALL(Disable(GR_GL_CULL_FACE));
        GL_CALL(FrontFace(GR_GL_CCW));

        this->hwBufferState(GrGpuBufferType::kXferCpuToGpu)->invalidate();
        this->hwBufferState(GrGpuBufferType::kXferGpuToCpu)->invalidate();

        if (plan.disable_desktop_legacy_state) {
            GL_CALL(Disable(GR_GL_POINT_SMOOTH));
            GL_CALL(Disable(GR_GL_LINE_SMOOTH));
            GL_CALL(Disable(GR_GL_POLYGON_SMOOTH));
            GL_CALL(Disable(GR_GL_POLYGON_STIPPLE));
            GL_CALL(Disable(GR_GL_COLOR_LOGIC_OP));
            GL_CALL(Disable(GR_GL_INDEX_LOGIC_OP));
        }
        if (plan.disable_color_table) {
            GL_CALL(Disable(GR_GL_COLOR_TABLE));
        }
        if (plan.disable_polygon_offset_fill) {
            GL_CALL(Disable(GR_GL_POLYGON_OFFSET_FILL));
            fHWWireframeEnabled = kUnknown_TriState;
        }
        if (plan.enable_vertex_program_point_size) {
            GL_CALL(Enable(GR_GL_VERTEX_PROGRAM_POINT_SIZE));
        }
        if (plan.enable_fetch_per_sample) {
            GL_CALL(Enable(GR_GL_FETCH_PER_SAMPLE));
        }
        fHWWriteToColor = kUnknown_TriState;
        GL_CALL(LineWidth(1));
        GL_CALL(Disable(GR_GL_DITHER));
        fHWClearColor[0] = fHWClearColor[1] = fHWClearColor[2] = fHWClearColor[3] = SK_FloatNaN;
    }

    if (plan.reset_msaa_state) {
        if (plan.enable_multisample) {
            GL_CALL(Enable(GR_GL_MULTISAMPLE));
        }
        fHWConservativeRasterEnabled = kUnknown_TriState;
    }

    fHWActiveTextureUnitIdx = -1;
    fLastPrimitiveType = static_cast<GrPrimitiveType>(-1);

    if (plan.reset_texture_bindings) {
        for (int s = 0; s < this->numTextureUnits(); ++s) {
            fHWTextureUnitBindings[s].invalidateAllTargets(false);
        }
        if (fSamplerObjectCache) {
            fSamplerObjectCache->invalidateBindings();
        }
    }

    if (plan.reset_blend) {
        fHWBlendState.invalidate();
    }

    if (plan.reset_view) {
        fHWScissorSettings.invalidate();
        fHWWindowRectsState.invalidate();
        fHWViewport.invalidate();
    }

    if (plan.reset_stencil) {
        fHWStencilSettings.invalidate();
        fHWStencilTestEnabled = kUnknown_TriState;
    }

    if (plan.reset_vertex) {
        fHWVertexArrayState.invalidate();
        this->hwBufferState(GrGpuBufferType::kVertex)->invalidate();
        this->hwBufferState(GrGpuBufferType::kIndex)->invalidate();
        this->hwBufferState(GrGpuBufferType::kDrawIndirect)->invalidate();
    }

    if (plan.reset_render_target) {
        fHWBoundRenderTargetUniqueID.makeInvalid();
        fHWSRGBFramebuffer = kUnknown_TriState;
        fBoundDrawFramebuffer = 0;
        if (plan.create_complete_fbo) {
            this->createCompleteFramebuffer();
        }
    }

    if (plan.reset_unpack_row_length) {
        GL_CALL(PixelStorei(GR_GL_UNPACK_ROW_LENGTH, 0));
    }
    if (plan.reset_pack_row_length) {
        GL_CALL(PixelStorei(GR_GL_PACK_ROW_LENGTH, 0));
    }
    if (plan.reset_pack_reverse_row_order) {
        GL_CALL(PixelStorei(GR_GL_PACK_REVERSE_ROW_ORDER, GR_GL_FALSE));
    }

    if (plan.reset_program) {
        fHWProgramID = 0;
        fHWProgram.reset();
    }
    ++fResetTimestampForTextureParameters;
}

static bool check_backend_texture(const GrBackendTexture& backendTex,
                                  const GrGLCaps& caps,
                                  GrGLTexture::Desc* desc,
                                  bool skipRectTexSupportCheck = false) {
    GrGLTextureInfo info;
    bool hasInfo = GrBackendTextures::GetGLTextureInfo(backendTex, &info);
    GrGLFormat glFmt = hasInfo ? GrGLFormatFromGLEnum(info.fFormat) : GrGLFormat::kUnknown;
    if (!skia_rs_ganesh_gl_gpu_validate_backend_texture(
                hasInfo,
                hasInfo ? info.fID : 0,
                hasInfo ? info.fFormat : 0,
                static_cast<uint32_t>(glFmt),
                hasInfo ? info.fTarget : 0,
                hasInfo && info.fProtected == skgpu::Protected::kYes,
                caps.supportsProtectedContent(),
                caps.shaderCaps()->fExternalTextureSupport,
                caps.rectangleTextureSupport(),
                skipRectTexSupportCheck,
                /*compressed_only=*/false)) {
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
    const GrBackendTextureData* btd = GrBackendSurfacePriv::GetBackendData(backendTex);
    auto glTextureData = static_cast<const GrGLBackendTextureData*>(btd);
    SkASSERT(glTextureData);
    return glTextureData->info().refParameters();
}

sk_sp<GrTexture> GrGLGpu::onWrapBackendTexture(const GrBackendTexture& backendTex,
                                               GrWrapOwnership ownership,
                                               GrWrapCacheable cacheable,
                                               GrIOType ioType) {
    GrGLTexture::Desc desc;
    if (!check_backend_texture(backendTex, this->glCaps(), &desc)) {
        return nullptr;
    }

    desc.fOwnership = (kBorrow_GrWrapOwnership == ownership) ? GrBackendObjectOwnership::kBorrowed
                                                             : GrBackendObjectOwnership::kOwned;

    GrMipmapStatus mipmapStatus =
            backendTex.hasMipmaps() ? GrMipmapStatus::kValid : GrMipmapStatus::kNotAllocated;

    auto texture = GrGLTexture::MakeWrapped(this,
                                            mipmapStatus,
                                            desc,
                                            get_gl_texture_params(backendTex),
                                            cacheable,
                                            ioType,
                                            backendTex.getLabel());
    if (this->glCaps().isFormatRenderable(backendTex.getBackendFormat(), 1)) {
        texture->baseLevelWasBoundToFBO();
    }
    return texture;
}

static bool check_compressed_backend_texture(const GrBackendTexture& backendTex,
                                             const GrGLCaps& caps,
                                             GrGLTexture::Desc* desc) {
    GrGLTextureInfo info;
    bool hasInfo = GrBackendTextures::GetGLTextureInfo(backendTex, &info);
    GrGLFormat glFmt = hasInfo ? GrGLFormatFromGLEnum(info.fFormat) : GrGLFormat::kUnknown;
    if (!skia_rs_ganesh_gl_gpu_validate_backend_texture(
                hasInfo,
                hasInfo ? info.fID : 0,
                hasInfo ? info.fFormat : 0,
                static_cast<uint32_t>(glFmt),
                hasInfo ? info.fTarget : 0,
                hasInfo && info.fProtected == skgpu::Protected::kYes,
                caps.supportsProtectedContent(),
                caps.shaderCaps()->fExternalTextureSupport,
                caps.rectangleTextureSupport(),
                false,
                /*compressed_only=*/true)) {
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

sk_sp<GrTexture> GrGLGpu::onWrapCompressedBackendTexture(const GrBackendTexture& backendTex,
                                                         GrWrapOwnership ownership,
                                                         GrWrapCacheable cacheable) {
    GrGLTexture::Desc desc;
    if (!check_compressed_backend_texture(backendTex, this->glCaps(), &desc)) {
        return nullptr;
    }

    desc.fOwnership = (kBorrow_GrWrapOwnership == ownership) ? GrBackendObjectOwnership::kBorrowed
                                                             : GrBackendObjectOwnership::kOwned;

    GrMipmapStatus mipmapStatus =
            backendTex.hasMipmaps() ? GrMipmapStatus::kValid : GrMipmapStatus::kNotAllocated;

    return GrGLTexture::MakeWrapped(this,
                                    mipmapStatus,
                                    desc,
                                    get_gl_texture_params(backendTex),
                                    cacheable,
                                    kRead_GrIOType,
                                    backendTex.getLabel());
}

sk_sp<GrTexture> GrGLGpu::onWrapRenderableBackendTexture(const GrBackendTexture& backendTex,
                                                         int sampleCnt,
                                                         GrWrapOwnership ownership,
                                                         GrWrapCacheable cacheable) {
    const GrGLCaps& caps = this->glCaps();

    GrGLTexture::Desc desc;
    if (!check_backend_texture(backendTex, this->glCaps(), &desc)) {
        return nullptr;
    }
    SkASSERT(caps.isFormatRenderable(desc.fFormat, sampleCnt));
    SkASSERT(caps.isFormatTexturable(desc.fFormat));

    if (GR_GL_TEXTURE_EXTERNAL == desc.fTarget) {
        return nullptr;
    }

    desc.fOwnership = (kBorrow_GrWrapOwnership == ownership) ? GrBackendObjectOwnership::kBorrowed
                                                             : GrBackendObjectOwnership::kOwned;

    sampleCnt = caps.getRenderTargetSampleCount(sampleCnt, desc.fFormat);
    SkASSERT(sampleCnt);

    GrGLRenderTarget::IDs rtIDs;
    if (!this->createRenderTargetObjects(desc, sampleCnt, &rtIDs)) {
        return nullptr;
    }

    GrMipmapStatus mipmapStatus =
            backendTex.hasMipmaps() ? GrMipmapStatus::kDirty : GrMipmapStatus::kNotAllocated;

    sk_sp<GrGLTextureRenderTarget> texRT(
            GrGLTextureRenderTarget::MakeWrapped(this,
                                                 sampleCnt,
                                                 desc,
                                                 get_gl_texture_params(backendTex),
                                                 rtIDs,
                                                 cacheable,
                                                 mipmapStatus,
                                                 backendTex.getLabel()));
    texRT->baseLevelWasBoundToFBO();
    return texRT;
}

sk_sp<GrRenderTarget> GrGLGpu::onWrapBackendRenderTarget(const GrBackendRenderTarget& backendRT) {
    GrGLFramebufferInfo info;
    if (!GrBackendRenderTargets::GetGLFramebufferInfo(backendRT, &info)) {
        return nullptr;
    }
    if (backendRT.isProtected() && !this->glCaps().supportsProtectedContent()) {
        return nullptr;
    }

    const auto format = GrBackendFormats::AsGLFormat(backendRT.getBackendFormat());
    if (!this->glCaps().isFormatRenderable(format, backendRT.sampleCnt())) {
        return nullptr;
    }

    int sampleCount = this->glCaps().getRenderTargetSampleCount(backendRT.sampleCnt(), format);

    GrGLRenderTarget::IDs rtIDs;
    if (sampleCount <= 1) {
        rtIDs.fSingleSampleFBOID = info.fFBOID;
        rtIDs.fMultisampleFBOID = GrGLRenderTarget::kUnresolvableFBOID;
    } else {
        rtIDs.fSingleSampleFBOID = GrGLRenderTarget::kUnresolvableFBOID;
        rtIDs.fMultisampleFBOID = info.fFBOID;
    }
    rtIDs.fMSColorRenderbufferID = 0;
    rtIDs.fRTFBOOwnership = GrBackendObjectOwnership::kBorrowed;
    rtIDs.fTotalMemorySamplesPerPixel = sampleCount;

    return GrGLRenderTarget::MakeWrapped(this,
                                         backendRT.dimensions(),
                                         format,
                                         sampleCount,
                                         rtIDs,
                                         backendRT.stencilBits(),
                                         skgpu::Protected(backendRT.isProtected()),
                                         /*label=*/"GLGpu_WrapBackendRenderTarget");
}

static bool check_write_and_transfer_input(GrGLTexture* glTex) {
    return glTex != nullptr && GR_GL_TEXTURE_EXTERNAL != glTex->target();
}

bool GrGLGpu::onWritePixels(GrSurface* surface,
                            SkIRect rect,
                            GrColorType surfaceColorType,
                            GrColorType srcColorType,
                            const GrMipLevel texels[],
                            int mipLevelCount,
                            bool prepForTexSampling) {
    auto glTex = static_cast<GrGLTexture*>(surface->asTexture());
    if (!check_write_and_transfer_input(glTex)) {
        return false;
    }

    this->bindTextureToScratchUnit(glTex->target(), glTex->textureID());

    if (mipLevelCount && this->glCaps().mipmapLevelControlSupport()) {
        auto params = glTex->parameters();
        GrGLTextureParameters::NonsamplerState nonsamplerState = params->nonsamplerState();
        int maxLevel = glTex->maxMipmapLevel();
        if (params->nonsamplerState().fBaseMipMapLevel != 0) {
            GL_CALL(TexParameteri(glTex->target(), GR_GL_TEXTURE_BASE_LEVEL, 0));
            nonsamplerState.fBaseMipMapLevel = 0;
        }
        if (params->nonsamplerState().fMaxMipmapLevel != maxLevel) {
            GL_CALL(TexParameteri(glTex->target(), GR_GL_TEXTURE_MAX_LEVEL, maxLevel));
            nonsamplerState.fBaseMipMapLevel = maxLevel;
        }
        params->set(nullptr, nonsamplerState, fResetTimestampForTextureParameters);
    }

    if (this->glCaps().flushBeforeWritePixels()) {
        GL_CALL(Flush());
    }

    SkASSERT(!GrGLFormatIsCompressed(glTex->format()));
    return this->uploadColorTypeTexData(glTex->format(),
                                        surfaceColorType,
                                        glTex->dimensions(),
                                        glTex->target(),
                                        rect,
                                        srcColorType,
                                        texels,
                                        mipLevelCount);
}

bool GrGLGpu::onTransferFromBufferToBuffer(sk_sp<GrGpuBuffer> src,
                                           size_t srcOffset,
                                           sk_sp<GrGpuBuffer> dst,
                                           size_t dstOffset,
                                           size_t size) {
    SkASSERT(!src->isMapped());
    SkASSERT(!dst->isMapped());

    auto glSrc = static_cast<const GrGLBuffer*>(src.get());
    auto glDst = static_cast<const GrGLBuffer*>(dst.get());

    this->bindBuffer(GrGpuBufferType::kXferCpuToGpu, glSrc);
    this->bindBuffer(GrGpuBufferType::kXferGpuToCpu, glDst);

    GL_CALL(CopyBufferSubData(
            GR_GL_PIXEL_UNPACK_BUFFER, GR_GL_PIXEL_PACK_BUFFER, srcOffset, dstOffset, size));
    return true;
}

bool GrGLGpu::onTransferPixelsTo(GrTexture* texture,
                                 SkIRect rect,
                                 GrColorType textureColorType,
                                 GrColorType bufferColorType,
                                 sk_sp<GrGpuBuffer> transferBuffer,
                                 size_t offset,
                                 size_t rowBytes) {
    GrGLTexture* glTex = static_cast<GrGLTexture*>(texture);
    SkASSERT(!GrGLFormatIsCompressed(glTex->format()));
    if (!check_write_and_transfer_input(glTex)) {
        return false;
    }

    static_assert(sizeof(int) == sizeof(int32_t), "");
    this->bindTextureToScratchUnit(glTex->target(), glTex->textureID());

    SkASSERT(!transferBuffer->isMapped());
    SkASSERT(!transferBuffer->isCpuBuffer());
    const GrGLBuffer* glBuffer = static_cast<const GrGLBuffer*>(transferBuffer.get());
    this->bindBuffer(GrGpuBufferType::kXferCpuToGpu, glBuffer);

    SkASSERT(SkIRect::MakeSize(texture->dimensions()).contains(rect));

    size_t bpp = GrColorTypeBytesPerPixel(bufferColorType);
    const size_t trimRowBytes = rect.width() * bpp;
    const void* pixels = reinterpret_cast<const void*>(offset);

    SkASSERT(glBuffer->size() >= offset + rowBytes * (rect.height() - 1) + trimRowBytes);

    bool restoreGLRowLength = false;
    if (trimRowBytes != rowBytes) {
        SkASSERT(this->glCaps().transferPixelsToRowBytesSupport());
        GL_CALL(PixelStorei(GR_GL_UNPACK_ROW_LENGTH, rowBytes / bpp));
        restoreGLRowLength = true;
    }

    GrGLFormat textureFormat = glTex->format();
    GrGLenum externalFormat = 0;
    GrGLenum externalType = 0;
    this->glCaps().getTexSubImageExternalFormatAndType(
            textureFormat, textureColorType, bufferColorType, &externalFormat, &externalType);
    if (!externalFormat || !externalType) {
        return false;
    }

    GL_CALL(PixelStorei(GR_GL_UNPACK_ALIGNMENT, 1));
    GL_CALL(TexSubImage2D(glTex->target(),
                          0,
                          rect.left(),
                          rect.top(),
                          rect.width(),
                          rect.height(),
                          externalFormat,
                          externalType,
                          pixels));

    if (restoreGLRowLength) {
        GL_CALL(PixelStorei(GR_GL_UNPACK_ROW_LENGTH, 0));
    }

    return true;
}

bool GrGLGpu::onTransferPixelsFrom(GrSurface* surface,
                                   SkIRect rect,
                                   GrColorType surfaceColorType,
                                   GrColorType dstColorType,
                                   sk_sp<GrGpuBuffer> transferBuffer,
                                   size_t offset) {
    auto* glBuffer = static_cast<GrGLBuffer*>(transferBuffer.get());
    SkASSERT(glBuffer->size() >=
             offset + (rect.width() * rect.height() * GrColorTypeBytesPerPixel(dstColorType)));

    this->bindBuffer(GrGpuBufferType::kXferGpuToCpu, glBuffer);

    auto offsetAsPtr = reinterpret_cast<void*>(offset);
    return this->readOrTransferPixelsFrom(
            surface, rect, surfaceColorType, dstColorType, offsetAsPtr, rect.width());
}

void GrGLGpu::unbindXferBuffer(GrGpuBufferType type) {
    SkASSERT(type == GrGpuBufferType::kXferCpuToGpu || type == GrGpuBufferType::kXferGpuToCpu);
    auto* xferBufferState = this->hwBufferState(type);
    if (skia_rs_ganesh_gl_gpu_should_unbind_xfer_buffer(
                static_cast<uint32_t>(this->glCaps().transferBufferType()),
                xferBufferState->fBufferZeroKnownBound)) {
        GL_CALL(BindBuffer(xferBufferState->fGLTarget, 0));
        xferBufferState->fBoundBufferUniqueID.makeInvalid();
        xferBufferState->fBufferZeroKnownBound = true;
    }
}

bool GrGLGpu::uploadColorTypeTexData(GrGLFormat textureFormat,
                                     GrColorType textureColorType,
                                     SkISize texDims,
                                     GrGLenum target,
                                     SkIRect dstRect,
                                     GrColorType srcColorType,
                                     const GrMipLevel texels[],
                                     int mipLevelCount) {
    SkASSERT(!GrGLFormatIsCompressed(textureFormat));
    SkASSERT(this->glCaps().isFormatTexturable(textureFormat));

    size_t bpp = GrColorTypeBytesPerPixel(srcColorType);
    GrGLenum externalFormat;
    GrGLenum externalType;
    this->glCaps().getTexSubImageExternalFormatAndType(
            textureFormat, textureColorType, srcColorType, &externalFormat, &externalType);
    if (!externalFormat || !externalType) {
        return false;
    }
    this->uploadTexData(
            texDims, target, dstRect, externalFormat, externalType, bpp, texels, mipLevelCount);
    return true;
}

bool GrGLGpu::uploadColorToTex(GrGLFormat textureFormat,
                               SkISize texDims,
                               GrGLenum target,
                               std::array<float, 4> color,
                               uint32_t levelMask) {
    GrColorType colorType;
    GrGLenum externalFormat, externalType;
    this->glCaps().getTexSubImageDefaultFormatTypeAndColorType(
            textureFormat, &externalFormat, &externalType, &colorType);
    if (colorType == GrColorType::kUnknown) {
        return false;
    }

    std::unique_ptr<char[]> pixelStorage;
    size_t bpp = 0;
    int numLevels = SkMipmap::ComputeLevelCount(texDims) + 1;
    STArray<16, GrMipLevel> levels;
    levels.resize(numLevels);
    SkISize levelDims = texDims;
    for (int i = 0; i < numLevels;
         ++i,
         levelDims = {std::max(levelDims.width() >> 1, 1), std::max(levelDims.height() >> 1, 1)}) {
        if (levelMask & (1 << i)) {
            if (!pixelStorage) {
                GrImageInfo ii(colorType, kUnpremul_SkAlphaType, nullptr, levelDims);
                size_t rb = ii.minRowBytes();
                pixelStorage.reset(new char[rb * levelDims.height()]);
                if (!GrClearImage(ii, pixelStorage.get(), ii.minRowBytes(), color)) {
                    return false;
                }
                bpp = ii.bpp();
            }
            levels[i] = {pixelStorage.get(), levelDims.width() * bpp, nullptr};
        }
    }
    this->uploadTexData(texDims,
                        target,
                        SkIRect::MakeSize(texDims),
                        externalFormat,
                        externalType,
                        bpp,
                        levels.begin(),
                        levels.size());
    return true;
}

void GrGLGpu::uploadTexData(SkISize texDims,
                            GrGLenum target,
                            SkIRect dstRect,
                            GrGLenum externalFormat,
                            GrGLenum externalType,
                            size_t bpp,
                            const GrMipLevel texels[],
                            int mipLevelCount) {
    SkASSERT(!texDims.isEmpty());
    SkASSERT(!dstRect.isEmpty());
    SkASSERT(SkIRect::MakeSize(texDims).contains(dstRect));
    SkASSERT(mipLevelCount > 0 && mipLevelCount <= SkMipmap::ComputeLevelCount(texDims) + 1);
    SkASSERT(mipLevelCount == 1 || dstRect == SkIRect::MakeSize(texDims));

    const GrGLCaps& caps = this->glCaps();
    bool restoreGLRowLength = false;

    this->unbindXferBuffer(GrGpuBufferType::kXferCpuToGpu);
    GL_CALL(PixelStorei(GR_GL_UNPACK_ALIGNMENT, 1));

    SkISize dims = dstRect.size();
    for (int level = 0; level < mipLevelCount;
         ++level, dims = {std::max(dims.width() >> 1, 1), std::max(dims.height() >> 1, 1)}) {
        if (!texels[level].fPixels) {
            continue;
        }
        const size_t trimRowBytes = dims.width() * bpp;
        const size_t rowBytes = texels[level].fRowBytes;

        SkiaRsUploadRowLengthPlan rowPlan = skia_rs_ganesh_gl_gpu_plan_upload_tex_row_length(
                caps.writePixelsRowBytesSupport(), rowBytes, trimRowBytes, bpp, restoreGLRowLength);
        if (rowPlan.set_unpack_row_length) {
            GL_CALL(PixelStorei(GR_GL_UNPACK_ROW_LENGTH, rowPlan.row_length));
            restoreGLRowLength = true;
        } else {
            SkASSERT(rowBytes == trimRowBytes);
        }

        GL_CALL(TexSubImage2D(target,
                              level,
                              dstRect.x(),
                              dstRect.y(),
                              dims.width(),
                              dims.height(),
                              externalFormat,
                              externalType,
                              texels[level].fPixels));
    }
    if (restoreGLRowLength) {
        SkASSERT(caps.writePixelsRowBytesSupport());
        GL_CALL(PixelStorei(GR_GL_UNPACK_ROW_LENGTH, 0));
    }
}

bool GrGLGpu::uploadCompressedTexData(SkTextureCompressionType compressionType,
                                      GrGLFormat format,
                                      SkISize dimensions,
                                      skgpu::Mipmapped mipmapped,
                                      GrGLenum target,
                                      const void* data,
                                      size_t dataSize) {
    SkASSERT(format != GrGLFormat::kUnknown);
    const GrGLCaps& caps = this->glCaps();

    GrGLenum internalFormat = caps.getTexImageOrStorageInternalFormat(format);
    if (!internalFormat) {
        return false;
    }

    SkASSERT(compressionType != SkTextureCompressionType::kNone);
    bool useTexStorage = caps.formatSupportsTexStorage(format);

    int numMipLevels = 1;
    if (mipmapped == skgpu::Mipmapped::kYes) {
        numMipLevels = SkMipmap::ComputeLevelCount(dimensions) + 1;
    }

    this->unbindXferBuffer(GrGpuBufferType::kXferCpuToGpu);

    if (useTexStorage) {
        GrGLenum error = GL_ALLOC_CALL(TexStorage2D(
                target, numMipLevels, internalFormat, dimensions.width(), dimensions.height()));
        if (error != GR_GL_NO_ERROR) {
            return false;
        }

        size_t offset = 0;
        for (int level = 0; level < numMipLevels; ++level) {
            size_t levelDataSize = SkCompressedDataSize(compressionType, dimensions, nullptr, false);
            error = GL_ALLOC_CALL(CompressedTexSubImage2D(target,
                                                          level,
                                                          0,
                                                          0,
                                                          dimensions.width(),
                                                          dimensions.height(),
                                                          internalFormat,
                                                          SkToInt(levelDataSize),
                                                          &((const char*)data)[offset]));
            if (error != GR_GL_NO_ERROR) {
                return false;
            }
            offset += levelDataSize;
            dimensions = {std::max(1, dimensions.width() / 2), std::max(1, dimensions.height() / 2)};
        }
    } else {
        size_t offset = 0;
        for (int level = 0; level < numMipLevels; ++level) {
            size_t levelDataSize = SkCompressedDataSize(compressionType, dimensions, nullptr, false);
            const char* rawLevelData = &((const char*)data)[offset];
            GrGLenum error = GL_ALLOC_CALL(CompressedTexImage2D(target,
                                                                level,
                                                                internalFormat,
                                                                dimensions.width(),
                                                                dimensions.height(),
                                                                0,
                                                                SkToInt(levelDataSize),
                                                                rawLevelData));
            if (error != GR_GL_NO_ERROR) {
                return false;
            }
            offset += levelDataSize;
            dimensions = {std::max(1, dimensions.width() / 2), std::max(1, dimensions.height() / 2)};
        }
    }
    return true;
}

bool GrGLGpu::renderbufferStorageMSAA(const GrGLContext& ctx,
                                      int sampleCount,
                                      GrGLenum format,
                                      int width,
                                      int height) {
    SkASSERT(GrGLCaps::kNone_MSFBOType != ctx.caps()->msFBOType());
    uint32_t kind = skia_rs_ganesh_gl_gpu_plan_msaa_rb_storage(
            static_cast<uint32_t>(ctx.caps()->msFBOType()));
    GrGLenum error = GR_GL_NO_ERROR;
    switch (kind) {
        case 2:
            error = GL_ALLOC_CALL(RenderbufferStorageMultisample(
                    GR_GL_RENDERBUFFER, sampleCount, format, width, height));
            break;
        case 3:
            error = GL_ALLOC_CALL(RenderbufferStorageMultisampleES2APPLE(
                    GR_GL_RENDERBUFFER, sampleCount, format, width, height));
            break;
        case 4:
            error = GL_ALLOC_CALL(RenderbufferStorageMultisampleES2EXT(
                    GR_GL_RENDERBUFFER, sampleCount, format, width, height));
            break;
        default:
            SkUNREACHABLE;
    }
    return error == GR_GL_NO_ERROR;
}

bool GrGLGpu::createRenderTargetObjects(const GrGLTexture::Desc& desc,
                                        int sampleCount,
                                        GrGLRenderTarget::IDs* rtIDs) {
    rtIDs->fMSColorRenderbufferID = 0;
    rtIDs->fMultisampleFBOID = 0;
    rtIDs->fRTFBOOwnership = GrBackendObjectOwnership::kOwned;
    rtIDs->fSingleSampleFBOID = 0;
    rtIDs->fTotalMemorySamplesPerPixel = 0;

    SkScopeExit cleanupOnFail([&] {
        if (rtIDs->fMSColorRenderbufferID) {
            GL_CALL(DeleteRenderbuffers(1, &rtIDs->fMSColorRenderbufferID));
        }
        if (rtIDs->fMultisampleFBOID != rtIDs->fSingleSampleFBOID) {
            this->deleteFramebuffer(rtIDs->fMultisampleFBOID);
        }
        if (rtIDs->fSingleSampleFBOID) {
            this->deleteFramebuffer(rtIDs->fSingleSampleFBOID);
        }
    });

    GrGLenum colorRenderbufferFormat = 0;
    uint32_t msaaMode = skia_rs_ganesh_gl_gpu_plan_create_rt_msaa_mode(
            static_cast<uint32_t>(desc.fFormat),
            sampleCount,
            static_cast<uint32_t>(this->glCaps().msFBOType()),
            this->glCaps().usesImplicitMSAAResolve());
    if (msaaMode == 0) {
        return false;
    }

    GL_CALL(GenFramebuffers(1, &rtIDs->fSingleSampleFBOID));
    if (!rtIDs->fSingleSampleFBOID) {
        RENDERENGINE_ABORTF("%s failed to GenFramebuffers!", __func__);
        return false;
    }

    if (msaaMode == 1) {
        rtIDs->fMultisampleFBOID = GrGLRenderTarget::kUnresolvableFBOID;
    } else if (msaaMode == 2) {
        rtIDs->fMultisampleFBOID = rtIDs->fSingleSampleFBOID;
    } else {
        GL_CALL(GenFramebuffers(1, &rtIDs->fMultisampleFBOID));
        if (!rtIDs->fMultisampleFBOID) {
            return false;
        }
        GL_CALL(GenRenderbuffers(1, &rtIDs->fMSColorRenderbufferID));
        if (!rtIDs->fMSColorRenderbufferID) {
            return false;
        }
        colorRenderbufferFormat = this->glCaps().getRenderbufferInternalFormat(desc.fFormat);
    }

#if defined(__has_feature)
#define IS_TSAN __has_feature(thread_sanitizer)
#else
#define IS_TSAN 0
#endif

    fHWBoundRenderTargetUniqueID.makeInvalid();
    if (rtIDs->fMSColorRenderbufferID) {
        SkASSERT(sampleCount > 1);
        GL_CALL(BindRenderbuffer(GR_GL_RENDERBUFFER, rtIDs->fMSColorRenderbufferID));
        if (!this->renderbufferStorageMSAA(*fGLContext,
                                           sampleCount,
                                           colorRenderbufferFormat,
                                           desc.fSize.width(),
                                           desc.fSize.height())) {
            return false;
        }
        this->bindFramebuffer(GR_GL_FRAMEBUFFER, rtIDs->fMultisampleFBOID);
        GL_CALL(FramebufferRenderbuffer(GR_GL_FRAMEBUFFER,
                                        GR_GL_COLOR_ATTACHMENT0,
                                        GR_GL_RENDERBUFFER,
                                        rtIDs->fMSColorRenderbufferID));
#if !IS_TSAN
        if (!this->glCaps().skipErrorChecks()) {
            GrGLenum status;
            GL_CALL_RET(status, CheckFramebufferStatus(GR_GL_FRAMEBUFFER));
            if (status != GR_GL_FRAMEBUFFER_COMPLETE) {
                return false;
            }
            if (this->glCaps().rebindColorAttachmentAfterCheckFramebufferStatus()) {
                GL_CALL(FramebufferRenderbuffer(
                        GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_RENDERBUFFER, 0));
                GL_CALL(FramebufferRenderbuffer(GR_GL_FRAMEBUFFER,
                                                GR_GL_COLOR_ATTACHMENT0,
                                                GR_GL_RENDERBUFFER,
                                                rtIDs->fMSColorRenderbufferID));
            }
        }
#endif
        rtIDs->fTotalMemorySamplesPerPixel += sampleCount;
    }
    this->bindFramebuffer(GR_GL_FRAMEBUFFER, rtIDs->fSingleSampleFBOID);
    GL_CALL(FramebufferTexture2D(
            GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, desc.fTarget, desc.fID, 0));
#if !IS_TSAN
    if (!this->glCaps().skipErrorChecks()) {
        GrGLenum status;
        GL_CALL_RET(status, CheckFramebufferStatus(GR_GL_FRAMEBUFFER));
        if (status != GR_GL_FRAMEBUFFER_COMPLETE) {
            return false;
        }
        if (this->glCaps().rebindColorAttachmentAfterCheckFramebufferStatus()) {
            GL_CALL(FramebufferTexture2D(
                    GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, desc.fTarget, 0, 0));
            GL_CALL(FramebufferTexture2D(
                    GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, desc.fTarget, desc.fID, 0));
        }
    }
#endif
#undef IS_TSAN

    ++rtIDs->fTotalMemorySamplesPerPixel;
    cleanupOnFail.clear();
    return true;
}

static sk_sp<GrTexture> return_null_texture() { return nullptr; }

static GrGLTextureParameters::SamplerOverriddenState set_initial_texture_params(
        const GrGLInterface* interface, const GrGLCaps&, GrGLenum target) {
    GrGLTextureParameters::SamplerOverriddenState state;
    state.fMinFilter = GR_GL_NEAREST;
    state.fMagFilter = GR_GL_NEAREST;
    state.fWrapS = GR_GL_CLAMP_TO_EDGE;
    state.fWrapT = GR_GL_CLAMP_TO_EDGE;
    GR_GL_CALL(interface, TexParameteri(target, GR_GL_TEXTURE_MAG_FILTER, state.fMagFilter));
    GR_GL_CALL(interface, TexParameteri(target, GR_GL_TEXTURE_MIN_FILTER, state.fMinFilter));
    GR_GL_CALL(interface, TexParameteri(target, GR_GL_TEXTURE_WRAP_S, state.fWrapS));
    GR_GL_CALL(interface, TexParameteri(target, GR_GL_TEXTURE_WRAP_T, state.fWrapT));
    return state;
}

sk_sp<GrTexture> GrGLGpu::onCreateTexture(SkISize dimensions,
                                          const GrBackendFormat& format,
                                          GrRenderable renderable,
                                          int renderTargetSampleCnt,
                                          skgpu::Budgeted budgeted,
                                          GrProtected isProtected,
                                          int mipLevelCount,
                                          uint32_t levelClearMask,
                                          std::string_view label) {
    if (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent()) {
        return nullptr;
    }
    SkASSERT(GrGLCaps::kNone_MSFBOType != this->glCaps().msFBOType() || renderTargetSampleCnt == 1);
    SkASSERT(mipLevelCount > 0);

    GrMipmapStatus mipmapStatus =
            mipLevelCount > 1 ? GrMipmapStatus::kDirty : GrMipmapStatus::kNotAllocated;
    GrGLTextureParameters::SamplerOverriddenState initialState;
    GrGLTexture::Desc texDesc;
    texDesc.fSize = dimensions;
    texDesc.fTarget = skia_rs_ganesh_gl_gpu_plan_create_texture_target(
            static_cast<uint32_t>(format.textureType()),
            mipLevelCount,
            this->glCaps().rectangleTextureSupport());
    if (texDesc.fTarget == 0) {
        return nullptr;
    }
    texDesc.fFormat = GrBackendFormats::AsGLFormat(format);
    texDesc.fOwnership = GrBackendObjectOwnership::kOwned;
    SkASSERT(texDesc.fFormat != GrGLFormat::kUnknown);
    SkASSERT(!GrGLFormatIsCompressed(texDesc.fFormat));
    texDesc.fIsProtected = skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                            this->glCaps().strictProtectedness());

    texDesc.fID = this->createTexture(dimensions,
                                      texDesc.fFormat,
                                      texDesc.fTarget,
                                      renderable,
                                      &initialState,
                                      mipLevelCount,
                                      texDesc.fIsProtected,
                                      label);
    if (!texDesc.fID) {
        return return_null_texture();
    }

    sk_sp<GrGLTexture> tex;
    if (renderable == GrRenderable::kYes) {
        GL_CALL(BindTexture(texDesc.fTarget, 0));
        GrGLRenderTarget::IDs rtIDDesc;
        if (!this->createRenderTargetObjects(texDesc, renderTargetSampleCnt, &rtIDDesc)) {
            GL_CALL(DeleteTextures(1, &texDesc.fID));
            return return_null_texture();
        }
        tex = sk_make_sp<GrGLTextureRenderTarget>(
                this, budgeted, renderTargetSampleCnt, texDesc, rtIDDesc, mipmapStatus, label);
        tex->baseLevelWasBoundToFBO();
    } else {
        tex = sk_make_sp<GrGLTexture>(this, budgeted, texDesc, mipmapStatus, label);
    }
    tex->parameters()->set(&initialState,
                           GrGLTextureParameters::NonsamplerState(),
                           fResetTimestampForTextureParameters);

    uint32_t clearStrat = skia_rs_ganesh_gl_gpu_plan_create_texture_clear_strategy(
            levelClearMask,
            this->glCaps().clearTextureSupport(),
            this->glCaps().canFormatBeFBOColorAttachment(GrBackendFormats::AsGLFormat(format)),
            this->glCaps().performColorClearsAsDraws());
    if (clearStrat == 1) {
        GrGLenum externalFormat, externalType;
        GrColorType colorType;
        this->glCaps().getTexSubImageDefaultFormatTypeAndColorType(
                texDesc.fFormat, &externalFormat, &externalType, &colorType);
        for (int i = 0; i < mipLevelCount; ++i) {
            if (levelClearMask & (1U << i)) {
                GL_CALL(ClearTexImage(tex->textureID(), i, externalFormat, externalType, nullptr));
            }
        }
    } else if (clearStrat == 2) {
        this->flushScissorTest(GrScissorTest::kDisabled);
        this->disableWindowRectangles();
        this->flushColorWrite(true);
        this->flushClearColor({0, 0, 0, 0});
        for (int i = 0; i < mipLevelCount; ++i) {
            if (levelClearMask & (1U << i)) {
                this->bindSurfaceFBOForPixelOps(
                        tex.get(), i, GR_GL_FRAMEBUFFER, kDst_TempFBOTarget);
                GL_CALL(Clear(GR_GL_COLOR_BUFFER_BIT));
                this->unbindSurfaceFBOForPixelOps(tex.get(), i, GR_GL_FRAMEBUFFER);
            }
        }
        fHWBoundRenderTargetUniqueID.makeInvalid();
    } else if (clearStrat == 3) {
        this->bindTextureToScratchUnit(texDesc.fTarget, tex->textureID());
        std::array<float, 4> zeros = {};
        this->uploadColorToTex(
                texDesc.fFormat, texDesc.fSize, texDesc.fTarget, zeros, levelClearMask);
    }
    return tex;
}

sk_sp<GrTexture> GrGLGpu::onCreateCompressedTexture(SkISize dimensions,
                                                    const GrBackendFormat& format,
                                                    skgpu::Budgeted budgeted,
                                                    skgpu::Mipmapped mipmapped,
                                                    GrProtected isProtected,
                                                    const void* data,
                                                    size_t dataSize) {
    if (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent()) {
        return nullptr;
    }
    SkTextureCompressionType compression = GrBackendFormatToCompressionType(format);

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

    if (data) {
        if (!this->uploadCompressedTexData(
                    compression, desc.fFormat, dimensions, mipmapped, GR_GL_TEXTURE_2D, data, dataSize)) {
            GL_CALL(DeleteTextures(1, &desc.fID));
            return nullptr;
        }
    }

    this->bindTextureToScratchUnit(GR_GL_TEXTURE_2D, 0);

    GrMipmapStatus mipmapStatus =
            mipmapped == skgpu::Mipmapped::kYes ? GrMipmapStatus::kValid : GrMipmapStatus::kNotAllocated;

    auto tex = sk_make_sp<GrGLTexture>(
            this, budgeted, desc, mipmapStatus, /*label=*/"GLGpuCreateCompressedTexture");
    tex->parameters()->set(&initialState,
                           GrGLTextureParameters::NonsamplerState(),
                           fResetTimestampForTextureParameters);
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

    SkTextureCompressionType compression = GrBackendFormatToCompressionType(format);

    GrGLTextureInfo info;
    GrGLTextureParameters::SamplerOverriddenState initialState;
    info.fTarget = GR_GL_TEXTURE_2D;
    info.fFormat = GrGLFormatToEnum(glFormat);
    info.fProtected = skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                       this->glCaps().strictProtectedness());
    info.fID = this->createCompressedTexture2D(
            dimensions, compression, glFormat, mipmapped, info.fProtected, &initialState);
    if (!info.fID) {
        return {};
    }

    this->bindTextureToScratchUnit(GR_GL_TEXTURE_2D, 0);

    auto parameters = sk_make_sp<GrGLTextureParameters>();
    parameters->set(&initialState,
                    GrGLTextureParameters::NonsamplerState(),
                    fResetTimestampForTextureParameters);

    return GrBackendTextures::MakeGL(
            dimensions.width(), dimensions.height(), mipmapped, info, std::move(parameters));
}

bool GrGLGpu::onUpdateCompressedBackendTexture(const GrBackendTexture& backendTexture,
                                               sk_sp<skgpu::RefCntedCallback> finishedCallback,
                                               const void* data,
                                               size_t length) {
    GrGLTextureInfo info;
    SkAssertResult(GrBackendTextures::GetGLTextureInfo(backendTexture, &info));

    GrBackendFormat format = backendTexture.getBackendFormat();
    GrGLFormat glFormat = GrBackendFormats::AsGLFormat(format);
    if (glFormat == GrGLFormat::kUnknown) {
        return false;
    }
    SkTextureCompressionType compression = GrBackendFormatToCompressionType(format);

    skgpu::Mipmapped mipmapped =
            backendTexture.hasMipmaps() ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;

    this->bindTextureToScratchUnit(info.fTarget, info.fID);

    if (backendTexture.hasMipmaps() && this->glCaps().mipmapLevelControlSupport()) {
        auto params = get_gl_texture_params(backendTexture);
        GrGLTextureParameters::NonsamplerState nonsamplerState = params->nonsamplerState();
        if (params->nonsamplerState().fBaseMipMapLevel != 0) {
            GL_CALL(TexParameteri(info.fTarget, GR_GL_TEXTURE_BASE_LEVEL, 0));
            nonsamplerState.fBaseMipMapLevel = 0;
        }
        int numMipLevels =
                SkMipmap::ComputeLevelCount(backendTexture.width(), backendTexture.height()) + 1;
        if (params->nonsamplerState().fMaxMipmapLevel != (numMipLevels - 1)) {
            GL_CALL(TexParameteri(info.fTarget, GR_GL_TEXTURE_MAX_LEVEL, numMipLevels - 1));
            nonsamplerState.fBaseMipMapLevel = numMipLevels - 1;
        }
        params->set(nullptr, nonsamplerState, fResetTimestampForTextureParameters);
    }

    bool result = this->uploadCompressedTexData(compression,
                                                glFormat,
                                                backendTexture.dimensions(),
                                                mipmapped,
                                                GR_GL_TEXTURE_2D,
                                                data,
                                                length);

    this->bindTextureToScratchUnit(info.fTarget, 0);
    return result;
}

int GrGLGpu::getCompatibleStencilIndex(GrGLFormat format) {
    if (this->glCaps().avoidStencilBuffers()) {
        return -1;
    }

    static const int kSize = 16;
    SkASSERT(this->glCaps().canFormatBeFBOColorAttachment(format));

    if (!this->glCaps().hasStencilFormatBeenDeterminedForFormat(format)) {
        int firstWorkingStencilFormatIndex = -1;
        const GrProtected kNotProtected = skgpu::Protected::kNo;

        GrGLuint colorID = this->createTexture({kSize, kSize},
                                               format,
                                               GR_GL_TEXTURE_2D,
                                               GrRenderable::kYes,
                                               nullptr,
                                               1,
                                               kNotProtected,
                                               /*label=*/"Skia");
        if (!colorID) {
            return -1;
        }
        GL_CALL(BindTexture(GR_GL_TEXTURE_2D, 0));

        GrGLuint fb = 0;
        GL_CALL(GenFramebuffers(1, &fb));
        this->bindFramebuffer(GR_GL_FRAMEBUFFER, fb);
        fHWBoundRenderTargetUniqueID.makeInvalid();
        GL_CALL(FramebufferTexture2D(
                GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_TEXTURE_2D, colorID, 0));
        GrGLuint sbRBID = 0;
        GL_CALL(GenRenderbuffers(1, &sbRBID));

        int stencilFmtCnt = this->glCaps().stencilFormats().size();
        if (sbRBID) {
            GL_CALL(BindRenderbuffer(GR_GL_RENDERBUFFER, sbRBID));
            for (int i = 0; i < stencilFmtCnt && sbRBID; ++i) {
                GrGLFormat sFmt = this->glCaps().stencilFormats()[i];
                GrGLenum error = GL_ALLOC_CALL(RenderbufferStorage(
                        GR_GL_RENDERBUFFER, GrGLFormatToEnum(sFmt), kSize, kSize));
                if (error == GR_GL_NO_ERROR) {
                    GL_CALL(FramebufferRenderbuffer(
                            GR_GL_FRAMEBUFFER, GR_GL_STENCIL_ATTACHMENT, GR_GL_RENDERBUFFER, sbRBID));
                    if (GrGLFormatIsPackedDepthStencil(sFmt)) {
                        GL_CALL(FramebufferRenderbuffer(GR_GL_FRAMEBUFFER,
                                                        GR_GL_DEPTH_ATTACHMENT,
                                                        GR_GL_RENDERBUFFER,
                                                        sbRBID));
                    } else {
                        GL_CALL(FramebufferRenderbuffer(
                                GR_GL_FRAMEBUFFER, GR_GL_DEPTH_ATTACHMENT, GR_GL_RENDERBUFFER, 0));
                    }
                    GrGLenum status;
                    GL_CALL_RET(status, CheckFramebufferStatus(GR_GL_FRAMEBUFFER));
                    if (status == GR_GL_FRAMEBUFFER_COMPLETE) {
                        firstWorkingStencilFormatIndex = i;
                        break;
                    }
                    GL_CALL(FramebufferRenderbuffer(
                            GR_GL_FRAMEBUFFER, GR_GL_STENCIL_ATTACHMENT, GR_GL_RENDERBUFFER, 0));
                    if (GrGLFormatIsPackedDepthStencil(sFmt)) {
                        GL_CALL(FramebufferRenderbuffer(
                                GR_GL_FRAMEBUFFER, GR_GL_DEPTH_ATTACHMENT, GR_GL_RENDERBUFFER, 0));
                    }
                }
            }
            GL_CALL(DeleteRenderbuffers(1, &sbRBID));
        }
        GL_CALL(DeleteTextures(1, &colorID));
        this->bindFramebuffer(GR_GL_FRAMEBUFFER, 0);
        this->deleteFramebuffer(fb);
        fGLContext->caps()->setStencilFormatIndexForFormat(format, firstWorkingStencilFormatIndex);
    }
    return this->glCaps().getStencilFormatIndexForFormat(format);
}

static void set_khr_debug_label(GrGLGpu* gpu, const GrGLuint id, std::string_view label) {
    const std::string khr_debug_label = label.empty() ? "Skia" : std::string(label);
    if (gpu->glCaps().debugSupport()) {
        GR_GL_CALL(gpu->glInterface(), ObjectLabel(GR_GL_TEXTURE, id, -1, khr_debug_label.c_str()));
    }
}

GrGLuint GrGLGpu::createCompressedTexture2D(
        SkISize dimensions,
        SkTextureCompressionType compression,
        GrGLFormat format,
        skgpu::Mipmapped mipmapped,
        GrProtected isProtected,
        GrGLTextureParameters::SamplerOverriddenState* initialState) {
    if (format == GrGLFormat::kUnknown) {
        return 0;
    }
    GrGLuint id = 0;
    GL_CALL(GenTextures(1, &id));
    if (!id) {
        return 0;
    }

    this->bindTextureToScratchUnit(GR_GL_TEXTURE_2D, id);
    set_khr_debug_label(this, id, /*label=*/"Skia");
    *initialState =
            set_initial_texture_params(this->glInterface(), this->glCaps(), GR_GL_TEXTURE_2D);

    SkASSERT(isProtected == skgpu::Protected::kNo || this->glCaps().supportsProtectedContent());
    SkASSERT(!this->glCaps().strictProtectedness() || isProtected == skgpu::Protected::kYes);

    if (GrProtected::kYes == isProtected) {
        if (this->glCaps().supportsProtectedContent()) {
            GL_CALL(TexParameteri(GR_GL_TEXTURE_2D, GR_GL_TEXTURE_PROTECTED_EXT, GR_GL_TRUE));
        } else {
            GL_CALL(DeleteTextures(1, &id));
            return 0;
        }
    }

    return id;
}

GrGLuint GrGLGpu::createTexture(SkISize dimensions,
                                GrGLFormat format,
                                GrGLenum target,
                                GrRenderable renderable,
                                GrGLTextureParameters::SamplerOverriddenState* initialState,
                                int mipLevelCount,
                                GrProtected isProtected,
                                std::string_view label) {
    SkASSERT(format != GrGLFormat::kUnknown);
    SkASSERT(!GrGLFormatIsCompressed(format));

    GrGLuint id = 0;
    GL_CALL(GenTextures(1, &id));
    if (!id) {
        return 0;
    }

    this->bindTextureToScratchUnit(target, id);
    set_khr_debug_label(this, id, label);

    if (GrRenderable::kYes == renderable && this->glCaps().textureUsageSupport()) {
        GL_CALL(TexParameteri(target, GR_GL_TEXTURE_USAGE, GR_GL_FRAMEBUFFER_ATTACHMENT));
    }

    if (initialState) {
        *initialState = set_initial_texture_params(this->glInterface(), this->glCaps(), target);
    } else {
        set_initial_texture_params(this->glInterface(), this->glCaps(), target);
    }

    SkASSERT(isProtected == skgpu::Protected::kNo || this->glCaps().supportsProtectedContent());
    SkASSERT(!this->glCaps().strictProtectedness() || isProtected == skgpu::Protected::kYes);

    if (GrProtected::kYes == isProtected) {
        if (this->glCaps().supportsProtectedContent()) {
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_PROTECTED_EXT, GR_GL_TRUE));
        } else {
            GL_CALL(DeleteTextures(1, &id));
            return 0;
        }
    }

    GrGLenum internalFormat = this->glCaps().getTexImageOrStorageInternalFormat(format);

    bool success = false;
    if (internalFormat) {
        if (this->glCaps().formatSupportsTexStorage(format)) {
            auto levelCount = std::max(mipLevelCount, 1);
            GrGLenum error = GL_ALLOC_CALL(TexStorage2D(
                    target, levelCount, internalFormat, dimensions.width(), dimensions.height()));
            success = (error == GR_GL_NO_ERROR);
        } else {
            GrGLenum externalFormat, externalType;
            this->glCaps().getTexImageExternalFormatAndType(format, &externalFormat, &externalType);
            GrGLenum error = GR_GL_NO_ERROR;
            if (externalFormat && externalType) {
                this->unbindXferBuffer(GrGpuBufferType::kXferCpuToGpu);
                for (int level = 0; level < mipLevelCount && error == GR_GL_NO_ERROR; level++) {
                    const int twoToTheMipLevel = 1 << level;
                    const int currentWidth = std::max(1, dimensions.width() / twoToTheMipLevel);
                    const int currentHeight = std::max(1, dimensions.height() / twoToTheMipLevel);
                    error = GL_ALLOC_CALL(TexImage2D(target,
                                                     level,
                                                     internalFormat,
                                                     currentWidth,
                                                     currentHeight,
                                                     0,
                                                     externalFormat,
                                                     externalType,
                                                     nullptr));
                }
                success = (error == GR_GL_NO_ERROR);
            }
        }
    }
    if (success) {
        return id;
    }
    GL_CALL(DeleteTextures(1, &id));
    return 0;
}

sk_sp<GrAttachment> GrGLGpu::makeStencilAttachment(const GrBackendFormat& colorFormat,
                                                   SkISize dimensions,
                                                   int numStencilSamples) {
    int sIdx = this->getCompatibleStencilIndex(GrBackendFormats::AsGLFormat(colorFormat));
    if (sIdx < 0) {
        return nullptr;
    }
    GrGLFormat sFmt = this->glCaps().stencilFormats()[sIdx];

    auto stencil = GrGLAttachment::MakeStencil(this, dimensions, numStencilSamples, sFmt);
    if (stencil) {
        fStats.incStencilAttachmentCreates();
    }
    return stencil;
}

sk_sp<GrAttachment> GrGLGpu::makeMSAAAttachment(SkISize dimensions,
                                                const GrBackendFormat& format,
                                                int numSamples,
                                                GrProtected isProtected,
                                                GrMemoryless isMemoryless) {
    SkASSERT(isMemoryless == GrMemoryless::kNo);
    return GrGLAttachment::MakeMSAA(
            this, dimensions, numSamples, GrBackendFormats::AsGLFormat(format));
}

sk_sp<GrGpuBuffer> GrGLGpu::onCreateBuffer(size_t size,
                                           GrGpuBufferType intendedType,
                                           GrAccessPattern accessPattern) {
    return GrGLBuffer::Make(this, size, intendedType, accessPattern);
}

void GrGLGpu::flushScissorTest(GrScissorTest scissorTest) {
    SkiaRsTriStateTogglePlan plan = skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(
            static_cast<uint8_t>(fHWScissorSettings.fEnabled),
            GrScissorTest::kEnabled == scissorTest);
    if (plan.need_call) {
        if (plan.enable) {
            GL_CALL(Enable(GR_GL_SCISSOR_TEST));
        } else {
            GL_CALL(Disable(GR_GL_SCISSOR_TEST));
        }
        fHWScissorSettings.fEnabled = static_cast<TriState>(plan.next_state);
    }
}

void GrGLGpu::flushScissorRect(const SkIRect& scissor, int rtHeight, GrSurfaceOrigin rtOrigin) {
    SkASSERT(fHWScissorSettings.fEnabled == TriState::kYes_TriState);
    SkiaRsNativeRectUpdatePlan plan = skia_rs_ganesh_gl_gpu_plan_native_rect_update(
            to_rs_native_rect(fHWScissorSettings.fRect),
            to_rs_irect(scissor),
            rtHeight,
            static_cast<int32_t>(rtOrigin));
    if (plan.need_call) {
        GL_CALL(Scissor(plan.native_rect.x,
                        plan.native_rect.y,
                        plan.native_rect.width,
                        plan.native_rect.height));
        fHWScissorSettings.fRect = from_rs_native_rect(plan.native_rect);
    }
}

void GrGLGpu::flushViewport(const SkIRect& viewport, int rtHeight, GrSurfaceOrigin rtOrigin) {
    SkiaRsNativeRectUpdatePlan plan = skia_rs_ganesh_gl_gpu_plan_native_rect_update(
            to_rs_native_rect(fHWViewport),
            to_rs_irect(viewport),
            rtHeight,
            static_cast<int32_t>(rtOrigin));
    if (plan.need_call) {
        GL_CALL(Viewport(plan.native_rect.x,
                         plan.native_rect.y,
                         plan.native_rect.width,
                         plan.native_rect.height));
        fHWViewport = from_rs_native_rect(plan.native_rect);
    }
}

void GrGLGpu::flushWindowRectangles(const GrWindowRectsState& windowState,
                                    const GrGLRenderTarget* rt,
                                    GrSurfaceOrigin origin) {
    using Mode = GrWindowRectsState::Mode;
    SkASSERT(!windowState.enabled() || !rt->glRTFBOIDis0());
    SkASSERT(windowState.numWindows() <= this->caps()->maxWindowRectangles());

    if (!this->caps()->maxWindowRectangles() ||
        fHWWindowRectsState.knownEqualTo(origin, rt->width(), rt->height(), windowState)) {
        return;
    }

    int numWindows = std::min(windowState.numWindows(), int(GrWindowRectangles::kMaxWindows));
    SkASSERT(windowState.numWindows() == numWindows);

    SkiaRsIRect srcRects[GrWindowRectangles::kMaxWindows];
    SkiaRsNativeRect glwindows[GrWindowRectangles::kMaxWindows];
    const SkIRect* skwindows = windowState.windows().data();
    for (int i = 0; i < numWindows; ++i) {
        srcRects[i] = to_rs_irect(skwindows[i]);
    }
    skia_rs_ganesh_gl_gpu_convert_window_rects(
            static_cast<int32_t>(origin), rt->height(), srcRects, numWindows, glwindows);

    GrGLenum glmode =
            skia_rs_ganesh_gl_gpu_window_rects_mode_to_gl(Mode::kExclusive == windowState.mode());
    GL_CALL(WindowRectangles(glmode, numWindows, reinterpret_cast<const int*>(glwindows)));
    fHWWindowRectsState.set(origin, rt->width(), rt->height(), windowState);
}

void GrGLGpu::disableWindowRectangles() {
    if (!this->caps()->maxWindowRectangles() || fHWWindowRectsState.knownDisabled()) {
        return;
    }
    GL_CALL(WindowRectangles(GR_GL_EXCLUSIVE, 0, nullptr));
    fHWWindowRectsState.setDisabled();
}

bool GrGLGpu::flushGLState(GrRenderTarget* renderTarget,
                           bool useMultisampleFBO,
                           const GrProgramInfo& programInfo) {
    this->handleDirtyContext();

    sk_sp<GrGLProgram> program =
            fProgramCache->findOrCreateProgram(this->getContext(), programInfo);
    if (!program) {
        GrCapsDebugf(this->caps(), "Failed to create program!\n");
        return false;
    }

    this->flushProgram(std::move(program));

    this->flushBlendAndColorWrite(programInfo.pipeline().getXferProcessor().getBlendInfo(),
                                  programInfo.pipeline().writeSwizzle());

    fHWProgram->updateUniforms(renderTarget, programInfo);

    GrGLRenderTarget* glRT = static_cast<GrGLRenderTarget*>(renderTarget);
    GrStencilSettings stencil;
    if (programInfo.isStencilEnabled()) {
        SkASSERT(glRT->getStencilAttachment(useMultisampleFBO));
        stencil.reset(*programInfo.userStencilSettings(),
                      programInfo.pipeline().hasStencilClip(),
                      glRT->numStencilBits(useMultisampleFBO));
    }
    this->flushStencil(stencil, programInfo.origin());
    this->flushWindowRectangles(
            programInfo.pipeline().getWindowRectsState(), glRT, programInfo.origin());
    this->flushConservativeRasterState(programInfo.pipeline().usesConservativeRaster());
    this->flushWireframeState(programInfo.pipeline().isWireframe());

    this->flushRenderTarget(glRT, useMultisampleFBO);
    return true;
}

void GrGLGpu::flushProgram(sk_sp<GrGLProgram> program) {
    if (!program) {
        fHWProgram.reset();
        fHWProgramID = 0;
        return;
    }
    SkASSERT((program == fHWProgram) == (fHWProgramID == program->programID()));
    if (program == fHWProgram) {
        return;
    }
    auto id = program->programID();
    SkASSERT(id);
    GL_CALL(UseProgram(id));
    fHWProgram = std::move(program);
    fHWProgramID = id;
}

void GrGLGpu::flushProgram(GrGLuint id) {
    SkASSERT(id);
    if (fHWProgramID == id) {
        SkASSERT(!fHWProgram);
        return;
    }
    fHWProgram.reset();
    GL_CALL(UseProgram(id));
    fHWProgramID = id;
}

void GrGLGpu::didDrawTo(GrRenderTarget* rt) {
    SkASSERT(fHWWriteToColor != kUnknown_TriState);
    if (fHWWriteToColor == kYes_TriState) {
        this->didWriteToSurface(rt, kTopLeft_GrSurfaceOrigin, /*bounds=*/nullptr);
    }
}

GrGLenum GrGLGpu::bindBuffer(GrGpuBufferType type, const GrBuffer* buffer) {
    this->handleDirtyContext();

    if (GrGpuBufferType::kIndex == type) {
        this->bindVertexArray(0);
    }

    auto* bufferState = this->hwBufferState(type);
    if (buffer->isCpuBuffer()) {
        if (!bufferState->fBufferZeroKnownBound) {
            GL_CALL(BindBuffer(bufferState->fGLTarget, 0));
            bufferState->fBufferZeroKnownBound = true;
            bufferState->fBoundBufferUniqueID.makeInvalid();
        }
    } else if (static_cast<const GrGpuBuffer*>(buffer)->uniqueID() !=
               bufferState->fBoundBufferUniqueID) {
        const GrGLBuffer* glBuffer = static_cast<const GrGLBuffer*>(buffer);
        GL_CALL(BindBuffer(bufferState->fGLTarget, glBuffer->bufferID()));
        bufferState->fBufferZeroKnownBound = false;
        bufferState->fBoundBufferUniqueID = glBuffer->uniqueID();
    }

    return bufferState->fGLTarget;
}

void GrGLGpu::clear(const GrScissorState& scissor,
                    std::array<float, 4> color,
                    GrRenderTarget* target,
                    bool useMultisampleFBO,
                    GrSurfaceOrigin origin) {
    SkASSERT(target);
    SkASSERT(!this->caps()->performColorClearsAsDraws());
    SkASSERT(!scissor.enabled() || !this->caps()->performPartialClearsAsDraws());

    this->handleDirtyContext();

    GrGLRenderTarget* glRT = static_cast<GrGLRenderTarget*>(target);

    this->flushRenderTarget(glRT, useMultisampleFBO);
    this->flushScissor(scissor, glRT->height(), origin);
    this->disableWindowRectangles();
    this->flushColorWrite(true);
    this->flushClearColor(color);
    GL_CALL(Clear(GR_GL_COLOR_BUFFER_BIT));
    this->didWriteToSurface(glRT, origin, scissor.enabled() ? &scissor.rect() : nullptr);
}

void GrGLGpu::beginCommandBuffer(GrGLRenderTarget* rt,
                                 bool useMultisampleFBO,
                                 const SkIRect& bounds,
                                 GrSurfaceOrigin origin,
                                 const GrOpsRenderPass::LoadAndStoreInfo& colorLoadStore,
                                 const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilLoadStore) {
    SkASSERT(!fIsExecutingCommandBuffer_DebugOnly);
    this->handleDirtyContext();
    this->flushRenderTarget(rt, useMultisampleFBO);
    SkDEBUGCODE(fIsExecutingCommandBuffer_DebugOnly = true);

    SkiaRsBeginCommandBufferPlan plan = skia_rs_ganesh_gl_gpu_plan_begin_command_buffer(
            this->glCaps().tiledRenderingSupport(),
            static_cast<int32_t>(origin),
            rt->height(),
            to_rs_irect(bounds),
            static_cast<uint32_t>(colorLoadStore.fLoadOp),
            static_cast<uint32_t>(stencilLoadStore.fLoadOp),
            static_cast<uint32_t>(stencilLoadStore.fStoreOp));

    if (plan.start_tiling) {
        SkASSERT(GrLoadOp::kLoad != stencilLoadStore.fLoadOp);
        GL_CALL(StartTiling(plan.tiling_bounds.x,
                            plan.tiling_bounds.y,
                            plan.tiling_bounds.width,
                            plan.tiling_bounds.height,
                            plan.tiling_preserve_mask));
    }

    if (plan.clear_color) {
        SkASSERT(!this->caps()->performColorClearsAsDraws());
        this->flushClearColor(colorLoadStore.fClearColor);
        this->flushColorWrite(true);
    }
    if (plan.clear_stencil) {
        SkASSERT(!this->caps()->performStencilClearsAsDraws());
        GL_CALL(StencilMask(0xffffffff));
        GL_CALL(ClearStencil(0));
    }
    if (plan.clear_mask) {
        this->flushScissorTest(GrScissorTest::kDisabled);
        this->disableWindowRectangles();
        GL_CALL(Clear(plan.clear_mask));
        if (plan.clear_color) {
            this->didWriteToSurface(rt, origin, nullptr);
        }
    }
}

void GrGLGpu::endCommandBuffer(GrGLRenderTarget* rt,
                               bool useMultisampleFBO,
                               const GrOpsRenderPass::LoadAndStoreInfo& colorLoadStore,
                               const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilLoadStore) {
    SkASSERT(fIsExecutingCommandBuffer_DebugOnly);
    this->handleDirtyContext();

    if (rt->uniqueID() != fHWBoundRenderTargetUniqueID ||
        useMultisampleFBO != fHWBoundFramebufferIsMSAA) {
        return;
    }

    SkiaRsEndCommandBufferPlan plan = skia_rs_ganesh_gl_gpu_plan_end_command_buffer(
            static_cast<uint32_t>(this->glCaps().invalidateFBType()),
            this->glCaps().tiledRenderingSupport(),
            rt->isFBO0(useMultisampleFBO),
            static_cast<uint32_t>(colorLoadStore.fStoreOp),
            static_cast<uint32_t>(stencilLoadStore.fLoadOp),
            static_cast<uint32_t>(stencilLoadStore.fStoreOp));

    if (plan.discard_count > 0) {
        if (plan.invalidate_fb_type ==
            static_cast<uint32_t>(GrGLCaps::kInvalidate_InvalidateFBType)) {
            GL_CALL(InvalidateFramebuffer(
                    GR_GL_FRAMEBUFFER, plan.discard_count, plan.discard_attachments));
        } else {
            SkASSERT(plan.invalidate_fb_type ==
                     static_cast<uint32_t>(GrGLCaps::kDiscard_InvalidateFBType));
            GL_CALL(DiscardFramebuffer(
                    GR_GL_FRAMEBUFFER, plan.discard_count, plan.discard_attachments));
        }
    }

    if (plan.end_tiling) {
        SkASSERT(GrStoreOp::kStore != stencilLoadStore.fStoreOp);
        GL_CALL(EndTiling(plan.tiling_preserve_mask));
    }

    SkDEBUGCODE(fIsExecutingCommandBuffer_DebugOnly = false);
}

void GrGLGpu::clearStencilClip(const GrScissorState& scissor,
                               bool insideStencilMask,
                               GrRenderTarget* target,
                               bool useMultisampleFBO,
                               GrSurfaceOrigin origin) {
    SkASSERT(target);
    SkASSERT(!this->caps()->performStencilClearsAsDraws());
    SkASSERT(!scissor.enabled() || !this->caps()->performPartialClearsAsDraws());
    this->handleDirtyContext();

    GrAttachment* sb = target->getStencilAttachment(useMultisampleFBO);
    if (!sb) {
        return;
    }

    GrGLint stencilBitCount = GrBackendFormatStencilBits(sb->backendFormat());
    SkiaRsClearStencilClipPlan plan =
            skia_rs_ganesh_gl_gpu_plan_clear_stencil_clip(stencilBitCount, insideStencilMask);

    GrGLRenderTarget* glRT = static_cast<GrGLRenderTarget*>(target);
    this->flushRenderTarget(glRT, useMultisampleFBO);
    this->flushScissor(scissor, glRT->height(), origin);
    this->disableWindowRectangles();

    GL_CALL(StencilMask(plan.stencil_mask));
    GL_CALL(ClearStencil(plan.clear_value));
    GL_CALL(Clear(GR_GL_STENCIL_BUFFER_BIT));
    fHWStencilSettings.invalidate();
}

bool GrGLGpu::readOrTransferPixelsFrom(GrSurface* surface,
                                       SkIRect rect,
                                       GrColorType surfaceColorType,
                                       GrColorType dstColorType,
                                       void* offsetOrPtr,
                                       int rowWidthInPixels) {
    SkASSERT(surface);

    auto format = GrBackendFormats::AsGLFormat(surface->backendFormat());
    GrGLRenderTarget* renderTarget = static_cast<GrGLRenderTarget*>(surface->asRenderTarget());
    if (!renderTarget && !this->glCaps().isFormatRenderable(format, 1)) {
        return false;
    }
    GrGLenum externalFormat = 0;
    GrGLenum externalType = 0;
    this->glCaps().getReadPixelsFormat(
            format, surfaceColorType, dstColorType, &externalFormat, &externalType);
    if (!externalFormat || !externalType) {
        return false;
    }

    if (renderTarget) {
        constexpr bool useMultisampleFBO = false;
        if (renderTarget->numSamples() > 1 && renderTarget->isFBO0(useMultisampleFBO)) {
            return false;
        }
        this->flushRenderTarget(renderTarget, useMultisampleFBO);
    } else {
        this->bindSurfaceFBOForPixelOps(surface, 0, GR_GL_FRAMEBUFFER, kSrc_TempFBOTarget);
        fHWBoundRenderTargetUniqueID.makeInvalid();
    }

    if (rowWidthInPixels != rect.width()) {
        SkASSERT(this->glCaps().readPixelsRowBytesSupport());
        GL_CALL(PixelStorei(GR_GL_PACK_ROW_LENGTH, rowWidthInPixels));
    }
    GL_CALL(PixelStorei(GR_GL_PACK_ALIGNMENT, 1));

    GL_CALL(ReadPixels(rect.left(),
                       rect.top(),
                       rect.width(),
                       rect.height(),
                       externalFormat,
                       externalType,
                       offsetOrPtr));

    if (rowWidthInPixels != rect.width()) {
        SkASSERT(this->glCaps().readPixelsRowBytesSupport());
        GL_CALL(PixelStorei(GR_GL_PACK_ROW_LENGTH, 0));
    }

    if (!renderTarget) {
        this->unbindSurfaceFBOForPixelOps(surface, 0, GR_GL_FRAMEBUFFER);
    }
    return true;
}

bool GrGLGpu::onReadPixels(GrSurface* surface,
                           SkIRect rect,
                           GrColorType surfaceColorType,
                           GrColorType dstColorType,
                           void* buffer,
                           size_t rowBytes) {
    SkASSERT(surface);
    size_t bytesPerPixel = GrColorTypeBytesPerPixel(dstColorType);
    SkASSERT(rowBytes == SkToSizeT(rect.width() * bytesPerPixel) || !(rowBytes % bytesPerPixel));
    int rowPixelWidth = skia_rs_ganesh_gl_gpu_compute_read_pixels_row_width(
            rect.width(), rowBytes, bytesPerPixel);
    this->unbindXferBuffer(GrGpuBufferType::kXferGpuToCpu);
    return this->readOrTransferPixelsFrom(
            surface, rect, surfaceColorType, dstColorType, buffer, rowPixelWidth);
}

GrOpsRenderPass* GrGLGpu::onGetOpsRenderPass(
        GrRenderTarget* rt,
        bool useMultisampleFBO,
        GrAttachment*,
        GrSurfaceOrigin origin,
        const SkIRect& bounds,
        const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
        const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo,
        const TArray<GrSurfaceProxy*, true>& sampledProxies,
        GrXferBarrierFlags renderPassXferBarriers) {
    if (!fCachedOpsRenderPass) {
        fCachedOpsRenderPass = std::make_unique<GrGLOpsRenderPass>(this);
    }
    if (useMultisampleFBO && rt->numSamples() == 1) {
        auto glRT = static_cast<GrGLRenderTarget*>(rt);
        if (!glRT->ensureDynamicMSAAAttachment()) {
            SkDebugf("WARNING: Failed to make dmsaa attachment. Render pass will be dropped.");
            return nullptr;
        }
    }
    fCachedOpsRenderPass->set(rt, useMultisampleFBO, bounds, origin, colorInfo, stencilInfo);
    return fCachedOpsRenderPass.get();
}

void GrGLGpu::flushRenderTarget(GrGLRenderTarget* target, bool useMultisampleFBO) {
    SkASSERT(target);
    GrGpuResource::UniqueID rtID = target->uniqueID();
    if (fHWBoundRenderTargetUniqueID != rtID || fHWBoundFramebufferIsMSAA != useMultisampleFBO ||
        target->mustRebind(useMultisampleFBO)) {
        target->bind(useMultisampleFBO);
#ifdef SK_DEBUG
        if (!this->glCaps().skipErrorChecks() &&
            !this->glCaps().rebindColorAttachmentAfterCheckFramebufferStatus()) {
            GrGLenum status;
            GL_CALL_RET(status, CheckFramebufferStatus(GR_GL_FRAMEBUFFER));
            if (status != GR_GL_FRAMEBUFFER_COMPLETE) {
                SkDebugf("GrGLGpu::flushRenderTargetNoColorWrites glCheckFramebufferStatus %x\n",
                         status);
            }
        }
#endif
        fHWBoundRenderTargetUniqueID = rtID;
        fHWBoundFramebufferIsMSAA = useMultisampleFBO;
        this->flushViewport(SkIRect::MakeSize(target->dimensions()),
                            target->height(),
                            kTopLeft_GrSurfaceOrigin);
    }

    if (this->glCaps().srgbWriteControl()) {
        this->flushFramebufferSRGB(this->caps()->isFormatSRGB(target->backendFormat()));
    }

    if (this->glCaps().shouldQueryImplementationReadSupport(target->format())) {
        GrGLint format;
        GrGLint type;
        GR_GL_GetIntegerv(this->glInterface(), GR_GL_IMPLEMENTATION_COLOR_READ_FORMAT, &format);
        GR_GL_GetIntegerv(this->glInterface(), GR_GL_IMPLEMENTATION_COLOR_READ_TYPE, &type);
        this->glCaps().didQueryImplementationReadSupport(target->format(), format, type);
    }
}

void GrGLGpu::flushFramebufferSRGB(bool enable) {
    SkiaRsTriStateTogglePlan plan = skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(
            static_cast<uint8_t>(fHWSRGBFramebuffer), enable);
    if (plan.need_call) {
        if (plan.enable) {
            GL_CALL(Enable(GR_GL_FRAMEBUFFER_SRGB));
        } else {
            GL_CALL(Disable(GR_GL_FRAMEBUFFER_SRGB));
        }
        fHWSRGBFramebuffer = static_cast<TriState>(plan.next_state);
    }
}

GrGLenum GrGLGpu::prepareToDraw(GrPrimitiveType primitiveType) {
    fStats.incNumDraws();
    bool lastValid = static_cast<uint8_t>(fLastPrimitiveType) < kNumGrPrimitiveTypes;
    SkiaRsPrepareToDrawPlan plan = skia_rs_ganesh_gl_gpu_plan_prepare_to_draw(
            static_cast<uint8_t>(primitiveType),
            lastValid,
            lastValid ? static_cast<uint8_t>(fLastPrimitiveType) : 0,
            this->glCaps().requiresCullFaceEnableDisableWhenDrawingLinesAfterNonLines());
    if (plan.toggle_cull_face) {
        GL_CALL(Enable(GR_GL_CULL_FACE));
        GL_CALL(Disable(GR_GL_CULL_FACE));
    }
    fLastPrimitiveType = primitiveType;
    return plan.gl_primitive_type;
}

void GrGLGpu::onResolveRenderTarget(GrRenderTarget* target, const SkIRect& resolveRect) {
    auto glRT = static_cast<GrGLRenderTarget*>(target);
    if (this->glCaps().framebufferResolvesMustBeFullSize()) {
        this->resolveRenderFBOs(
                glRT, SkIRect::MakeSize(glRT->dimensions()), ResolveDirection::kMSAAToSingle);
    } else {
        this->resolveRenderFBOs(glRT, resolveRect, ResolveDirection::kMSAAToSingle);
    }
}

void GrGLGpu::resolveRenderFBOs(GrGLRenderTarget* rt,
                                const SkIRect& resolveRect,
                                ResolveDirection resolveDirection,
                                bool invalidateReadBufferAfterBlit) {
    this->handleDirtyContext();
    rt->bindForResolve(resolveDirection);

    const GrGLCaps& caps = this->glCaps();
    fHWBoundRenderTargetUniqueID.makeInvalid();

    bool readIsMsaa = (resolveDirection == ResolveDirection::kMSAAToSingle);
    SkiaRsResolveFboPlan plan = skia_rs_ganesh_gl_gpu_plan_resolve_render_fbos(
            static_cast<uint32_t>(caps.msFBOType()),
            static_cast<uint32_t>(caps.invalidateFBType()),
            static_cast<uint8_t>(resolveDirection),
            invalidateReadBufferAfterBlit,
            rt->isFBO0(readIsMsaa));

    if (plan.use_apple_resolve) {
        SkASSERT(resolveDirection != ResolveDirection::kSingleToMSAA);
        SkASSERT(resolveRect == SkIRect::MakeSize(rt->dimensions()));
        GrScissorState scissor(rt->dimensions());
        SkAssertResult(scissor.set(resolveRect));
        this->flushScissor(scissor, rt->height(), kTopLeft_GrSurfaceOrigin);
        this->disableWindowRectangles();
        GL_CALL(ResolveMultisampleFramebuffer());
    } else {
        SkASSERT(!caps.framebufferResolvesMustBeFullSize() ||
                 resolveRect == SkIRect::MakeSize(rt->dimensions()));
        int l = resolveRect.x();
        int b = resolveRect.y();
        int r = resolveRect.x() + resolveRect.width();
        int t = resolveRect.y() + resolveRect.height();

        this->flushScissorTest(GrScissorTest::kDisabled);
        this->disableWindowRectangles();
        GL_CALL(BlitFramebuffer(l, b, r, t, l, b, r, t, GR_GL_COLOR_BUFFER_BIT, GR_GL_NEAREST));
    }

    if (plan.invalidate_read_buffer) {
        GrGLenum colorDiscardAttachment = plan.discard_attachment;
        if (plan.invalidate_fb_type ==
            static_cast<uint32_t>(GrGLCaps::kInvalidate_InvalidateFBType)) {
            GL_CALL(InvalidateFramebuffer(GR_GL_READ_FRAMEBUFFER, 1, &colorDiscardAttachment));
        } else {
            SkASSERT(plan.invalidate_fb_type ==
                     static_cast<uint32_t>(GrGLCaps::kDiscard_InvalidateFBType));
            rt->bind(plan.read_buffer_is_msaa);
            GL_CALL(DiscardFramebuffer(GR_GL_FRAMEBUFFER, 1, &colorDiscardAttachment));
        }
    }
}

namespace {

void set_gl_stencil(const GrGLInterface* gl,
                    const GrStencilSettings::Face& face,
                    GrGLenum glFace) {
    GrGLenum glFunc = GrToGLStencilFunc(face.fTest);
    GrGLenum glFailOp = skia_rs_ganesh_gl_gpu_stencil_op_to_gl(static_cast<uint8_t>(face.fFailOp));
    GrGLenum glPassOp = skia_rs_ganesh_gl_gpu_stencil_op_to_gl(static_cast<uint8_t>(face.fPassOp));

    GrGLint ref = face.fRef;
    GrGLint mask = face.fTestMask;
    GrGLint writeMask = face.fWriteMask;

    if (GR_GL_FRONT_AND_BACK == glFace) {
        GR_GL_CALL(gl, StencilFunc(glFunc, ref, mask));
        GR_GL_CALL(gl, StencilMask(writeMask));
        GR_GL_CALL(gl, StencilOp(glFailOp, GR_GL_KEEP, glPassOp));
    } else {
        GR_GL_CALL(gl, StencilFuncSeparate(glFace, glFunc, ref, mask));
        GR_GL_CALL(gl, StencilMaskSeparate(glFace, writeMask));
        GR_GL_CALL(gl, StencilOpSeparate(glFace, glFailOp, GR_GL_KEEP, glPassOp));
    }
}

}  // namespace

void GrGLGpu::flushStencil(const GrStencilSettings& stencilSettings, GrSurfaceOrigin origin) {
    if (stencilSettings.isDisabled()) {
        this->disableStencil();
    } else if (fHWStencilSettings != stencilSettings ||
               (stencilSettings.isTwoSided() && fHWStencilOrigin != origin)) {
        SkiaRsTriStateTogglePlan toggle = skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(
                static_cast<uint8_t>(fHWStencilTestEnabled), true);
        if (toggle.need_call) {
            GL_CALL(Enable(GR_GL_STENCIL_TEST));
            fHWStencilTestEnabled = static_cast<TriState>(toggle.next_state);
        }
        if (!stencilSettings.isTwoSided()) {
            set_gl_stencil(this->glInterface(),
                           stencilSettings.singleSidedFace(),
                           GR_GL_FRONT_AND_BACK);
        } else {
            set_gl_stencil(this->glInterface(),
                           stencilSettings.postOriginCWFace(origin),
                           GR_GL_FRONT);
            set_gl_stencil(this->glInterface(),
                           stencilSettings.postOriginCCWFace(origin),
                           GR_GL_BACK);
        }
        fHWStencilSettings = stencilSettings;
        fHWStencilOrigin = origin;
    }
}

void GrGLGpu::disableStencil() {
    SkiaRsTriStateTogglePlan toggle = skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(
            static_cast<uint8_t>(fHWStencilTestEnabled), false);
    if (toggle.need_call) {
        GL_CALL(Disable(GR_GL_STENCIL_TEST));
        fHWStencilTestEnabled = static_cast<TriState>(toggle.next_state);
        fHWStencilSettings.invalidate();
    }
}

void GrGLGpu::flushConservativeRasterState(bool enabled) {
    if (this->caps()->conservativeRasterSupport()) {
        SkiaRsTriStateTogglePlan toggle = skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(
                static_cast<uint8_t>(fHWConservativeRasterEnabled), enabled);
        if (toggle.need_call) {
            if (toggle.enable) {
                GL_CALL(Enable(GR_GL_CONSERVATIVE_RASTERIZATION));
            } else {
                GL_CALL(Disable(GR_GL_CONSERVATIVE_RASTERIZATION));
            }
            fHWConservativeRasterEnabled = static_cast<TriState>(toggle.next_state);
        }
    }
}

void GrGLGpu::flushWireframeState(bool enabled) {
    if (this->caps()->wireframeSupport()) {
        SkiaRsTriStateTogglePlan toggle = skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(
                static_cast<uint8_t>(fHWWireframeEnabled), this->caps()->wireframeMode() || enabled);
        if (toggle.need_call) {
            GL_CALL(PolygonMode(GR_GL_FRONT_AND_BACK, toggle.enable ? GR_GL_LINE : GR_GL_FILL));
            fHWWireframeEnabled = static_cast<TriState>(toggle.next_state);
        }
    }
}

void GrGLGpu::flushBlendAndColorWrite(const skgpu::BlendInfo& blendInfo,
                                      const skgpu::Swizzle& swizzle) {
    SkiaRsCachedBlendState cur{
            static_cast<uint8_t>(fHWBlendState.fEquation),
            static_cast<uint8_t>(fHWBlendState.fSrcCoeff),
            static_cast<uint8_t>(fHWBlendState.fDstCoeff),
            {fHWBlendState.fConstColor.fR,
             fHWBlendState.fConstColor.fG,
             fHWBlendState.fConstColor.fB,
             fHWBlendState.fConstColor.fA},
            fHWBlendState.fConstColorValid,
            static_cast<uint8_t>(fHWBlendState.fEnabled),
    };
    float bc[4] = {blendInfo.fBlendConstant.fR,
                   blendInfo.fBlendConstant.fG,
                   blendInfo.fBlendConstant.fB,
                   blendInfo.fBlendConstant.fA};

    SkiaRsBlendFlushPlan plan = skia_rs_ganesh_gl_gpu_plan_blend_and_color_write(
            &cur,
            static_cast<uint8_t>(blendInfo.fEquation),
            static_cast<uint8_t>(blendInfo.fSrcBlend),
            static_cast<uint8_t>(blendInfo.fDstBlend),
            bc,
            blendInfo.fWritesColor,
            swizzle.asKey(),
            this->glCaps().neverDisableColorWrites(),
            static_cast<uint32_t>(this->ctxInfo().vendor()),
            this->glCaps().mustResetBlendFuncBetweenDualSourceAndDisable());

    if (plan.call_disable_blend) {
        GL_CALL(Disable(GR_GL_BLEND));
    }
    if (plan.call_enable_blend) {
        GL_CALL(Enable(GR_GL_BLEND));
    }
    if (plan.call_blend_equation) {
        GL_CALL(BlendEquation(plan.gl_blend_equation));
    }
    if (plan.call_blend_func) {
        GL_CALL(BlendFunc(plan.gl_src_coeff, plan.gl_dst_coeff));
    }
    if (plan.call_blend_color) {
        GL_CALL(BlendColor(
                plan.blend_color[0], plan.blend_color[1], plan.blend_color[2], plan.blend_color[3]));
    }

    fHWBlendState.fEquation = static_cast<skgpu::BlendEquation>(plan.next_state.equation);
    fHWBlendState.fSrcCoeff = static_cast<skgpu::BlendCoeff>(plan.next_state.src_coeff);
    fHWBlendState.fDstCoeff = static_cast<skgpu::BlendCoeff>(plan.next_state.dst_coeff);
    fHWBlendState.fConstColor = {plan.next_state.const_color[0],
                                 plan.next_state.const_color[1],
                                 plan.next_state.const_color[2],
                                 plan.next_state.const_color[3]};
    fHWBlendState.fConstColorValid = plan.next_state.const_color_valid;
    fHWBlendState.fEnabled = static_cast<TriState>(plan.next_state.enabled);

    this->flushColorWrite(plan.write_color);
}

void GrGLGpu::bindTexture(int unitIdx,
                          GrSamplerState samplerState,
                          const skgpu::Swizzle& swizzle,
                          GrGLTexture* texture) {
    SkASSERT(texture);

#ifdef SK_DEBUG
    if (!this->caps()->npotTextureTileSupport()) {
        if (samplerState.isRepeatedX()) {
            SkASSERT(SkIsPow2(texture->width()));
        }
        if (samplerState.isRepeatedY()) {
            SkASSERT(SkIsPow2(texture->height()));
        }
    }
#endif

    GrGpuResource::UniqueID textureID = texture->uniqueID();
    GrGLenum target = texture->target();
    if (fHWTextureUnitBindings[unitIdx].boundID(target) != textureID) {
        this->setTextureUnit(unitIdx);
        GL_CALL(BindTexture(target, texture->textureID()));
        fHWTextureUnitBindings[unitIdx].setBoundID(target, textureID);
    }

    if (samplerState.mipmapped() == skgpu::Mipmapped::kYes) {
        if (!this->caps()->mipmapSupport() || texture->mipmapped() == skgpu::Mipmapped::kNo) {
            SkASSERT(!samplerState.isAniso());
        } else {
            SkASSERT(!texture->mipmapsAreDirty());
        }
    }

    const auto& oldS = texture->parameters()->samplerOverriddenState();
    const auto& oldN = texture->parameters()->nonsamplerState();
    SkiaRsSamplerOverriddenState rsOldS{
            oldS.fMinFilter,
            oldS.fMagFilter,
            oldS.fWrapS,
            oldS.fWrapT,
            oldS.fMinLOD,
            oldS.fMaxLOD,
            oldS.fMaxAniso,
            oldS.fBorderColorInvalid,
    };
    SkiaRsNonsamplerState rsOldN{
            oldN.fBaseMipMapLevel,
            oldN.fMaxMipmapLevel,
            oldN.fSwizzleIsRGBA,
    };

    SkiaRsBindTextureParamsPlan plan;
    skia_rs_ganesh_gl_gpu_plan_bind_texture_params(
            static_cast<uint32_t>(samplerState.filter()),
            static_cast<uint32_t>(samplerState.mipmapMode()),
            static_cast<uint32_t>(samplerState.wrapModeX()),
            static_cast<uint32_t>(samplerState.wrapModeY()),
            samplerState.maxAniso(),
            this->caps()->mipmapSupport(),
            texture->mipmapped() == skgpu::Mipmapped::kYes,
            texture->maxMipmapLevel(),
            texture->textureType() == GrTextureType::kExternal,
            texture->parameters()->resetTimestamp(),
            fResetTimestampForTextureParameters,
            this->glCaps().useSamplerObjects(),
            this->glCaps().mustSetAnyTexParameterToEnableMipmapping(),
            this->glCaps().mipmapLodControlSupport(),
            this->glCaps().clampToBorderSupport(),
            this->caps()->anisoSupport(),
            this->glCaps().maxTextureMaxAnisotropy(),
            this->glCaps().textureSwizzleSupport(),
            static_cast<uint32_t>(this->glStandard()),
            this->glCaps().mipmapLevelControlSupport(),
            this->glCaps().dontSetBaseOrMaxLevelForExternalTextures(),
            &rsOldS,
            &rsOldN,
            &plan);

    if (static_cast<GrSamplerState::MipmapMode>(plan.effective_mipmap_mode) !=
        samplerState.mipmapMode()) {
        samplerState = GrSamplerState(samplerState.wrapModeX(),
                                      samplerState.wrapModeY(),
                                      samplerState.filter(),
                                      static_cast<GrSamplerState::MipmapMode>(
                                              plan.effective_mipmap_mode));
    }

    GrGLTextureParameters::SamplerOverriddenState newSamplerState;
    const GrGLTextureParameters::SamplerOverriddenState* samplerStateToRecord = nullptr;
    if (plan.use_sampler_object) {
        fSamplerObjectCache->bindSampler(unitIdx, samplerState);
        if (plan.set_min_filter_workaround_with_sampler_obj) {
            this->setTextureUnit(unitIdx);
            GL_CALL(TexParameteri(
                    target, GR_GL_TEXTURE_MIN_FILTER, plan.new_sampler_state.min_filter));
            newSamplerState = oldS;
            newSamplerState.fMinFilter = plan.new_sampler_state.min_filter;
            samplerStateToRecord = &newSamplerState;
        }
    } else {
        if (fSamplerObjectCache) {
            fSamplerObjectCache->unbindSampler(unitIdx);
        }
        newSamplerState.fMinFilter = plan.new_sampler_state.min_filter;
        newSamplerState.fMagFilter = plan.new_sampler_state.mag_filter;
        newSamplerState.fWrapS = plan.new_sampler_state.wrap_s;
        newSamplerState.fWrapT = plan.new_sampler_state.wrap_t;
        newSamplerState.fMinLOD = plan.new_sampler_state.min_lod;
        newSamplerState.fMaxLOD = plan.new_sampler_state.max_lod;
        newSamplerState.fMaxAniso = plan.new_sampler_state.max_aniso;
        newSamplerState.fBorderColorInvalid = plan.new_sampler_state.border_color_invalid;
        samplerStateToRecord = &newSamplerState;

        if (plan.set_mag_filter) {
            this->setTextureUnit(unitIdx);
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_MAG_FILTER, newSamplerState.fMagFilter));
        }
        if (plan.set_min_filter) {
            this->setTextureUnit(unitIdx);
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_MIN_FILTER, newSamplerState.fMinFilter));
        }
        if (plan.set_min_lod) {
            this->setTextureUnit(unitIdx);
            GL_CALL(TexParameterf(target, GR_GL_TEXTURE_MIN_LOD, newSamplerState.fMinLOD));
        }
        if (plan.set_max_lod) {
            this->setTextureUnit(unitIdx);
            GL_CALL(TexParameterf(target, GR_GL_TEXTURE_MAX_LOD, newSamplerState.fMaxLOD));
        }
        if (plan.set_wrap_s) {
            this->setTextureUnit(unitIdx);
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_WRAP_S, newSamplerState.fWrapS));
        }
        if (plan.set_wrap_t) {
            this->setTextureUnit(unitIdx);
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_WRAP_T, newSamplerState.fWrapT));
        }
        if (plan.set_border_color) {
            this->setTextureUnit(unitIdx);
            static const GrGLfloat kTransparentBlack[4] = {0.f, 0.f, 0.f, 0.f};
            GL_CALL(TexParameterfv(target, GR_GL_TEXTURE_BORDER_COLOR, kTransparentBlack));
        }
        if (plan.set_max_aniso) {
            GL_CALL(TexParameterf(target, GR_GL_TEXTURE_MAX_ANISOTROPY, newSamplerState.fMaxAniso));
        }
    }

    GrGLTextureParameters::NonsamplerState newNonsamplerState;
    newNonsamplerState.fBaseMipMapLevel = plan.new_nonsampler_state.base_mipmap_level;
    newNonsamplerState.fMaxMipmapLevel = plan.new_nonsampler_state.max_mipmap_level;
    newNonsamplerState.fSwizzleIsRGBA = plan.new_nonsampler_state.swizzle_is_rgba;

    if (plan.set_swizzle_rgba_desktop || plan.set_swizzle_rgba_gles) {
        static constexpr GrGLenum kRGBA[4]{GR_GL_RED, GR_GL_GREEN, GR_GL_BLUE, GR_GL_ALPHA};
        this->setTextureUnit(unitIdx);
        if (plan.set_swizzle_rgba_desktop) {
            static_assert(sizeof(kRGBA[0]) == sizeof(GrGLint));
            GL_CALL(TexParameteriv(
                    target, GR_GL_TEXTURE_SWIZZLE_RGBA, reinterpret_cast<const GrGLint*>(kRGBA)));
        } else {
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_SWIZZLE_R, kRGBA[0]));
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_SWIZZLE_G, kRGBA[1]));
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_SWIZZLE_B, kRGBA[2]));
            GL_CALL(TexParameteri(target, GR_GL_TEXTURE_SWIZZLE_A, kRGBA[3]));
        }
    }
    if (plan.set_base_mipmap_level) {
        this->setTextureUnit(unitIdx);
        GL_CALL(TexParameteri(
                target, GR_GL_TEXTURE_BASE_LEVEL, newNonsamplerState.fBaseMipMapLevel));
    }
    if (plan.set_max_mipmap_level) {
        this->setTextureUnit(unitIdx);
        GL_CALL(TexParameteri(target, GR_GL_TEXTURE_MAX_LEVEL, newNonsamplerState.fMaxMipmapLevel));
    }
    texture->parameters()->set(
            samplerStateToRecord, newNonsamplerState, fResetTimestampForTextureParameters);
}

void GrGLGpu::onResetTextureBindings() {
    static constexpr GrGLenum kTargets[] = {
            GR_GL_TEXTURE_2D, GR_GL_TEXTURE_RECTANGLE, GR_GL_TEXTURE_EXTERNAL};
    for (int i = 0; i < this->numTextureUnits(); ++i) {
        this->setTextureUnit(i);
        for (auto target : kTargets) {
            if (fHWTextureUnitBindings[i].hasBeenModified(target)) {
                GL_CALL(BindTexture(target, 0));
            }
        }
        fHWTextureUnitBindings[i].invalidateAllTargets(true);
    }
}

void GrGLGpu::flushColorWrite(bool writeColor) {
    SkiaRsTriStateTogglePlan toggle = skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(
            static_cast<uint8_t>(fHWWriteToColor), writeColor);
    if (toggle.need_call) {
        GrGLboolean mask = toggle.enable ? GR_GL_TRUE : GR_GL_FALSE;
        GL_CALL(ColorMask(mask, mask, mask, mask));
        fHWWriteToColor = static_cast<TriState>(toggle.next_state);
    }
}

void GrGLGpu::flushClearColor(std::array<float, 4> color) {
    SkiaRsClearColorPlan plan = skia_rs_ganesh_gl_gpu_plan_clear_color(
            fHWClearColor, color.data(), this->glCaps().clearToBoundaryValuesIsBroken());
    if (plan.need_update) {
        GL_CALL(ClearColor(plan.rgba[0], plan.rgba[1], plan.rgba[2], plan.rgba[3]));
        fHWClearColor[0] = plan.rgba[0];
        fHWClearColor[1] = plan.rgba[1];
        fHWClearColor[2] = plan.rgba[2];
        fHWClearColor[3] = plan.rgba[3];
    }
}

void GrGLGpu::setTextureUnit(int unit) {
    SkASSERT(unit >= 0 && unit < this->numTextureUnits());
    if (unit != fHWActiveTextureUnitIdx) {
        GL_CALL(ActiveTexture(GR_GL_TEXTURE0 + unit));
        fHWActiveTextureUnitIdx = unit;
    }
}

void GrGLGpu::bindTextureToScratchUnit(GrGLenum target, GrGLint textureID) {
    int lastUnitIdx = this->numTextureUnits() - 1;
    if (lastUnitIdx != fHWActiveTextureUnitIdx) {
        GL_CALL(ActiveTexture(GR_GL_TEXTURE0 + lastUnitIdx));
        fHWActiveTextureUnitIdx = lastUnitIdx;
    }
    fHWTextureUnitBindings[lastUnitIdx].invalidateForScratchUse(target);
    GL_CALL(BindTexture(target, textureID));
}

static inline bool can_blit_framebuffer_for_copy_surface(const GrSurface* dst,
                                                         const GrSurface* src,
                                                         const SkIRect& srcRect,
                                                         const SkIRect& dstRect,
                                                         const GrGLCaps& caps) {
    int dstSampleCnt = 0;
    int srcSampleCnt = 0;
    if (const GrRenderTarget* rt = dst->asRenderTarget()) {
        dstSampleCnt = rt->numSamples();
    }
    if (const GrRenderTarget* rt = src->asRenderTarget()) {
        srcSampleCnt = rt->numSamples();
    }
    SkASSERT((dstSampleCnt > 0) == SkToBool(dst->asRenderTarget()));
    SkASSERT((srcSampleCnt > 0) == SkToBool(src->asRenderTarget()));

    GrGLFormat dstFormat = GrBackendFormats::AsGLFormat(dst->backendFormat());
    GrGLFormat srcFormat = GrBackendFormats::AsGLFormat(src->backendFormat());

    const GrGLTexture* dstTex = static_cast<const GrGLTexture*>(dst->asTexture());
    const GrGLTexture* srcTex = static_cast<const GrGLTexture*>(src->asTexture());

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

    return caps.canCopyAsBlit(dstFormat,
                              dstSampleCnt,
                              dstTexTypePtr,
                              srcFormat,
                              srcSampleCnt,
                              srcTexTypePtr,
                              src->getBoundsRect(),
                              true,
                              srcRect,
                              dstRect);
}

static bool rt_has_msaa_render_buffer(const GrGLRenderTarget* rt, const GrGLCaps& glCaps) {
    return skia_rs_ganesh_gl_gpu_rt_has_msaa_render_buffer(
            rt->numSamples(), glCaps.usesMSAARenderBuffers(), rt->isFBO0(/*multisample=*/true));
}

static inline bool can_copy_texsubimage(const GrSurface* dst,
                                        const GrSurface* src,
                                        const GrGLCaps& caps) {
    const GrGLRenderTarget* dstRT = static_cast<const GrGLRenderTarget*>(dst->asRenderTarget());
    const GrGLRenderTarget* srcRT = static_cast<const GrGLRenderTarget*>(src->asRenderTarget());
    const GrGLTexture* dstTex = static_cast<const GrGLTexture*>(dst->asTexture());
    const GrGLTexture* srcTex = static_cast<const GrGLTexture*>(src->asTexture());

    bool dstHasMSAARenderBuffer = dstRT ? rt_has_msaa_render_buffer(dstRT, caps) : false;
    bool srcHasMSAARenderBuffer = srcRT ? rt_has_msaa_render_buffer(srcRT, caps) : false;

    GrGLFormat dstFormat = GrBackendFormats::AsGLFormat(dst->backendFormat());
    GrGLFormat srcFormat = GrBackendFormats::AsGLFormat(src->backendFormat());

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

    return caps.canCopyTexSubImage(dstFormat,
                                   dstHasMSAARenderBuffer,
                                   dstTexTypePtr,
                                   srcFormat,
                                   srcHasMSAARenderBuffer,
                                   srcTexTypePtr);
}

void GrGLGpu::bindSurfaceFBOForPixelOps(GrSurface* surface,
                                        int mipLevel,
                                        GrGLenum fboTarget,
                                        TempFBOTarget tempFBOTarget) {
    GrGLRenderTarget* rt = static_cast<GrGLRenderTarget*>(surface->asRenderTarget());
    if (!rt || mipLevel > 0) {
        SkASSERT(surface->asTexture());
        GrGLTexture* texture = static_cast<GrGLTexture*>(surface->asTexture());
        GrGLuint texID = texture->textureID();
        GrGLenum target = texture->target();
        GrGLuint* tempFBOID =
                (kSrc_TempFBOTarget == tempFBOTarget) ? &fTempSrcFBOID : &fTempDstFBOID;

        if (0 == *tempFBOID) {
            GR_GL_CALL(this->glInterface(), GenFramebuffers(1, tempFBOID));
        }

        this->bindFramebuffer(fboTarget, *tempFBOID);
        GR_GL_CALL(this->glInterface(),
                   FramebufferTexture2D(
                           fboTarget, GR_GL_COLOR_ATTACHMENT0, target, texID, mipLevel));
        if (mipLevel == 0) {
            texture->baseLevelWasBoundToFBO();
        }
    } else {
        rt->bindForPixelOps(fboTarget);
    }
}

void GrGLGpu::unbindSurfaceFBOForPixelOps(GrSurface* surface, int mipLevel, GrGLenum fboTarget) {
    if (mipLevel > 0 || !surface->asRenderTarget()) {
        SkASSERT(surface->asTexture());
        GrGLenum textureTarget = static_cast<GrGLTexture*>(surface->asTexture())->target();
        GR_GL_CALL(this->glInterface(),
                   FramebufferTexture2D(fboTarget, GR_GL_COLOR_ATTACHMENT0, textureTarget, 0, 0));
    }
}

void GrGLGpu::onFBOChanged() {
    if (fHasUnflushedQueries &&
        this->caps()->workarounds().flush_queries_before_deleting_or_unbinding_fbo) {
        this->forcefullyFlushQueries();
    }
#ifdef SK_DEBUG
    if (fIsExecutingCommandBuffer_DebugOnly) {
        SkDebugf("WARNING: GL FBO binding changed while executing a command buffer. "
                 "This will severely hurt performance.\n");
    }
#endif
}

void GrGLGpu::createCompleteFramebuffer() {
    SkASSERT(this->caps()->workarounds().ensure_previous_framebuffer_not_deleted);
    SkASSERT(!fTriedToCreateCompleteFBO && !fCompleteFBOID);
    fTriedToCreateCompleteFBO = true;

    GrGLuint fboid = 0;
    GrGLuint rbid = 0;
    GL_CALL(GenFramebuffers(1, &fboid));
    GL_CALL(GenRenderbuffers(1, &rbid));
    if (!fboid || !rbid) {
        if (fboid) {
            GL_CALL(DeleteFramebuffers(1, &fboid));
        }
        if (rbid) {
            GL_CALL(DeleteRenderbuffers(1, &rbid));
        }
        return;
    }

    GrGLenum format = skia_rs_ganesh_gl_gpu_complete_fbo_rb_format(
            this->glCaps().canFormatBeFBOColorAttachment(GrGLFormat::kRGBA8));
    GL_CALL(BindRenderbuffer(GR_GL_RENDERBUFFER, rbid));
    GL_CALL(RenderbufferStorage(GR_GL_RENDERBUFFER, format, 1, 1));

    this->invalidateBoundRenderTarget();
    GL_CALL(BindFramebuffer(GR_GL_FRAMEBUFFER, fboid));
    fBoundDrawFramebuffer = fboid;
    this->onFBOChanged();
    GL_CALL(FramebufferRenderbuffer(
            GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_RENDERBUFFER, rbid));

#if defined(__has_feature)
#define SK_GL_COMPLETE_FBO_IS_TSAN __has_feature(thread_sanitizer)
#else
#define SK_GL_COMPLETE_FBO_IS_TSAN 0
#endif
#if defined(SK_DEBUG) && !SK_GL_COMPLETE_FBO_IS_TSAN
    if (!this->glCaps().skipErrorChecks()) {
        GrGLenum status;
        GL_CALL_RET(status, CheckFramebufferStatus(GR_GL_FRAMEBUFFER));
        if (status != GR_GL_FRAMEBUFFER_COMPLETE) {
            SkDebugf("WARNING: ensure_previous_framebuffer_not_deleted FBO is incomplete (0x%x)\n",
                     status);
        }
        if (this->glCaps().rebindColorAttachmentAfterCheckFramebufferStatus()) {
            GL_CALL(FramebufferRenderbuffer(
                    GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_RENDERBUFFER, rbid));
        }
    }
#endif
#undef SK_GL_COMPLETE_FBO_IS_TSAN

    fCompleteFBOID = fboid;
}

void GrGLGpu::bindFramebuffer(GrGLenum target, GrGLuint fboid) {
    if (fCompleteFBOID && fboid != fCompleteFBOID) {
        GL_CALL(BindFramebuffer(target, fCompleteFBOID));
    }
    GL_CALL(BindFramebuffer(target, fboid));
    if (target == GR_GL_FRAMEBUFFER || target == GR_GL_DRAW_FRAMEBUFFER) {
        fBoundDrawFramebuffer = fboid;
    }
    this->onFBOChanged();
}

void GrGLGpu::deleteFramebuffer(GrGLuint fboid) {
    this->handleDirtyContext();
    SkiaRsDeleteFboWorkaroundPlan plan = skia_rs_ganesh_gl_gpu_plan_delete_fbo_workarounds(
            fboid,
            fBoundDrawFramebuffer,
            fHasUnflushedQueries,
            this->caps()->workarounds().flush_queries_before_deleting_or_unbinding_fbo,
            this->caps()->workarounds().unbind_attachments_on_bound_render_fbo_delete,
            this->caps()->workarounds().ensure_previous_framebuffer_not_deleted);

    if (plan.flush_queries) {
        this->forcefullyFlushQueries();
    }
    if (plan.unbind_attachments) {
        GL_CALL(FramebufferRenderbuffer(
                GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_RENDERBUFFER, 0));
        GL_CALL(FramebufferRenderbuffer(
                GR_GL_FRAMEBUFFER, GR_GL_STENCIL_ATTACHMENT, GR_GL_RENDERBUFFER, 0));
        GL_CALL(FramebufferRenderbuffer(
                GR_GL_FRAMEBUFFER, GR_GL_DEPTH_ATTACHMENT, GR_GL_RENDERBUFFER, 0));
    }
    if (plan.rebind_zero_first) {
        SkASSERT(!fCompleteFBOID || fboid != fCompleteFBOID);
        this->invalidateBoundRenderTarget();
        this->bindFramebuffer(GR_GL_FRAMEBUFFER, 0);
    }

    GL_CALL(DeleteFramebuffers(1, &fboid));

    if (plan.clear_bound_draw_fbo) {
        fBoundDrawFramebuffer = 0;
        this->onFBOChanged();
    }
}

bool GrGLGpu::onCopySurface(GrSurface* dst,
                            const SkIRect& dstRect,
                            GrSurface* src,
                            const SkIRect& srcRect,
                            GrSamplerState::Filter filter) {
    bool preferCopy = SkToBool(dst->asRenderTarget());
    bool scalingCopy = dstRect.size() != srcRect.size();
    auto dstFormat = GrBackendFormats::AsGLFormat(dst->backendFormat());
    bool canDraw =
            this->glCaps().canCopyAsDraw(dstFormat, SkToBool(src->asTexture()), scalingCopy);
    bool canTexSub = !scalingCopy && can_copy_texsubimage(dst, src, this->glCaps());
    bool canBlit =
            can_blit_framebuffer_for_copy_surface(dst, src, srcRect, dstRect, this->glCaps());

    SkiaRsCopySurfacePlan plan = skia_rs_ganesh_gl_gpu_plan_copy_surface(
            preferCopy, scalingCopy, canDraw, canTexSub, canBlit);

    for (size_t i = 0; i < plan.count; ++i) {
        switch (plan.steps[i]) {
            case 1: {  // CopyAsDraw
                GrRenderTarget* dstRT = dst->asRenderTarget();
                bool drawToMultisampleFBO = dstRT && dstRT->numSamples() > 1;
                if (this->copySurfaceAsDraw(
                            dst, drawToMultisampleFBO, src, srcRect, dstRect, filter)) {
                    return true;
                }
                break;
            }
            case 2:  // CopyTexSubImage
                this->copySurfaceAsCopyTexSubImage(dst, src, srcRect, dstRect.topLeft());
                return true;
            case 3:  // BlitFramebuffer
                return this->copySurfaceAsBlitFramebuffer(dst, src, srcRect, dstRect, filter);
            default:
                break;
        }
    }
    return false;
}

bool GrGLGpu::createCopyProgram(GrTexture* srcTex) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);

    int progIdx = TextureToCopyProgramIdx(srcTex);
    const GrShaderCaps* shaderCaps = this->caps()->shaderCaps();
    SkSLType samplerType = SkSLCombinedSamplerTypeForTextureType(srcTex->textureType());

    if (!fCopyProgramArrayBuffer) {
        static const GrGLfloat vdata[] = {0, 0, 0, 1, 1, 0, 1, 1};
        fCopyProgramArrayBuffer = GrGLBuffer::Make(
                this, sizeof(vdata), GrGpuBufferType::kVertex, kStatic_GrAccessPattern);
        if (!fCopyProgramArrayBuffer ||
            !fCopyProgramArrayBuffer->updateData(
                    vdata, /*offset=*/0, sizeof(vdata), /*preserve=*/false)) {
            fCopyProgramArrayBuffer.reset();
            return false;
        }
    }

    SkASSERT(!fCopyPrograms[progIdx].fProgram);
    GL_CALL_RET(fCopyPrograms[progIdx].fProgram, CreateProgram());
    if (!fCopyPrograms[progIdx].fProgram) {
        return false;
    }

    GrShaderVar aVertex("a_vertex", SkSLType::kHalf2, GrShaderVar::TypeModifier::In);
    GrShaderVar uTexCoordXform(
            "u_texCoordXform", SkSLType::kHalf4, GrShaderVar::TypeModifier::Uniform);
    GrShaderVar uPosXform("u_posXform", SkSLType::kHalf4, GrShaderVar::TypeModifier::Uniform);
    GrShaderVar uTexture("u_texture", samplerType);
    GrShaderVar vTexCoord("v_texCoord", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out);

    SkString vshaderTxt;
    if (shaderCaps->fNoPerspectiveInterpolationSupport) {
        if (const char* extension = shaderCaps->noperspectiveInterpolationExtensionString()) {
            vshaderTxt.appendf("#extension %s : require\n", extension);
        }
        vTexCoord.addModifier("noperspective");
    }

    aVertex.appendDecl(shaderCaps, &vshaderTxt);
    vshaderTxt.append(";");
    uTexCoordXform.appendDecl(shaderCaps, &vshaderTxt);
    vshaderTxt.append(";");
    uPosXform.appendDecl(shaderCaps, &vshaderTxt);
    vshaderTxt.append(";");
    vTexCoord.appendDecl(shaderCaps, &vshaderTxt);
    vshaderTxt.append(";");

    const uint8_t* bodyPtr = nullptr;
    size_t bodyLen = 0;
    skia_rs_ganesh_gl_gpu_copy_program_sksl_body(/*is_fragment=*/false, &bodyPtr, &bodyLen);
    vshaderTxt.append(reinterpret_cast<const char*>(bodyPtr), bodyLen);

    SkString fshaderTxt;
    if (shaderCaps->fNoPerspectiveInterpolationSupport) {
        if (const char* extension = shaderCaps->noperspectiveInterpolationExtensionString()) {
            fshaderTxt.appendf("#extension %s : require\n", extension);
        }
    }
    vTexCoord.setTypeModifier(GrShaderVar::TypeModifier::In);
    vTexCoord.appendDecl(shaderCaps, &fshaderTxt);
    fshaderTxt.append(";");
    uTexture.appendDecl(shaderCaps, &fshaderTxt);
    fshaderTxt.append(";");
    skia_rs_ganesh_gl_gpu_copy_program_sksl_body(/*is_fragment=*/true, &bodyPtr, &bodyLen);
    fshaderTxt.append(reinterpret_cast<const char*>(bodyPtr), bodyLen);

    std::string vertexSkSL{vshaderTxt.c_str(), vshaderTxt.size()};
    std::string fragmentSkSL{fshaderTxt.c_str(), fshaderTxt.size()};

    auto errorHandler = this->getContext()->priv().getShaderErrorHandler();
    SkSL::NativeShader glsl[kGrShaderTypeCount];
    SkSL::ProgramSettings settings;
    SkSL::Program::Interface interface;
    skgpu::SkSLToGLSL(shaderCaps,
                      vertexSkSL,
                      SkSL::ProgramKind::kVertex,
                      settings,
                      &glsl[kVertex_GrShaderType],
                      &interface,
                      errorHandler);
    GrGLuint vshader = GrGLCompileAndAttachShader(*fGLContext,
                                                  fCopyPrograms[progIdx].fProgram,
                                                  GR_GL_VERTEX_SHADER,
                                                  glsl[kVertex_GrShaderType],
                                                  /*shaderWasCached=*/false,
                                                  fProgramCache->stats(),
                                                  errorHandler);
    SkASSERT(interface == SkSL::Program::Interface());
    if (!vshader) {
        cleanup_program(this, &fCopyPrograms[progIdx].fProgram, nullptr, nullptr);
        return false;
    }

    skgpu::SkSLToGLSL(shaderCaps,
                      fragmentSkSL,
                      SkSL::ProgramKind::kFragment,
                      settings,
                      &glsl[kFragment_GrShaderType],
                      &interface,
                      errorHandler);
    GrGLuint fshader = GrGLCompileAndAttachShader(*fGLContext,
                                                  fCopyPrograms[progIdx].fProgram,
                                                  GR_GL_FRAGMENT_SHADER,
                                                  glsl[kFragment_GrShaderType],
                                                  /*shaderWasCached=*/false,
                                                  fProgramCache->stats(),
                                                  errorHandler);
    SkASSERT(interface == SkSL::Program::Interface());
    if (!fshader) {
        cleanup_program(this, &fCopyPrograms[progIdx].fProgram, &vshader, nullptr);
        return false;
    }

    const std::string* sksl[kGrShaderTypeCount] = {&vertexSkSL, &fragmentSkSL};
    GL_CALL(LinkProgram(fCopyPrograms[progIdx].fProgram));
    if (!GrGLCheckLinkStatus(this,
                             fCopyPrograms[progIdx].fProgram,
                             /*shaderWasCached=*/false,
                             errorHandler,
                             sksl,
                             glsl)) {
        cleanup_program(this, &fCopyPrograms[progIdx].fProgram, &vshader, &fshader);
        return false;
    }

    GL_CALL_RET(fCopyPrograms[progIdx].fTextureUniform,
                GetUniformLocation(fCopyPrograms[progIdx].fProgram, "u_texture"));
    GL_CALL_RET(fCopyPrograms[progIdx].fPosXformUniform,
                GetUniformLocation(fCopyPrograms[progIdx].fProgram, "u_posXform"));
    GL_CALL_RET(fCopyPrograms[progIdx].fTexCoordXformUniform,
                GetUniformLocation(fCopyPrograms[progIdx].fProgram, "u_texCoordXform"));
    GL_CALL(BindAttribLocation(fCopyPrograms[progIdx].fProgram, 0, "a_vertex"));

    cleanup_program(this, nullptr, &vshader, &fshader);
    return true;
}

bool GrGLGpu::createMipmapProgram(int progIdx) {
    const int numTaps = skia_rs_ganesh_gl_gpu_mipmap_program_num_taps(progIdx);
    const GrShaderCaps* shaderCaps = this->caps()->shaderCaps();

    SkASSERT(!fMipmapPrograms[progIdx].fProgram);
    GL_CALL_RET(fMipmapPrograms[progIdx].fProgram, CreateProgram());
    if (!fMipmapPrograms[progIdx].fProgram) {
        return false;
    }

    GrShaderVar aVertex("a_vertex", SkSLType::kHalf2, GrShaderVar::TypeModifier::In);
    GrShaderVar uTexCoordXform(
            "u_texCoordXform", SkSLType::kHalf4, GrShaderVar::TypeModifier::Uniform);
    GrShaderVar uTexture("u_texture", SkSLType::kTexture2DSampler);
    auto vTexCoords = std::to_array<GrShaderVar>({
            GrShaderVar("v_texCoord0", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out),
            GrShaderVar("v_texCoord1", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out),
            GrShaderVar("v_texCoord2", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out),
            GrShaderVar("v_texCoord3", SkSLType::kHalf2, GrShaderVar::TypeModifier::Out),
    });

    SkString vshaderTxt;
    if (shaderCaps->fNoPerspectiveInterpolationSupport) {
        if (const char* extension = shaderCaps->noperspectiveInterpolationExtensionString()) {
            vshaderTxt.appendf("#extension %s : require\n", extension);
        }
        vTexCoords[0].addModifier("noperspective");
        vTexCoords[1].addModifier("noperspective");
        vTexCoords[2].addModifier("noperspective");
        vTexCoords[3].addModifier("noperspective");
    }

    aVertex.appendDecl(shaderCaps, &vshaderTxt);
    vshaderTxt.append(";");
    uTexCoordXform.appendDecl(shaderCaps, &vshaderTxt);
    vshaderTxt.append(";");
    for (int i = 0; i < numTaps; ++i) {
        vTexCoords[i].appendDecl(shaderCaps, &vshaderTxt);
        vshaderTxt.append(";");
    }

    const uint8_t* bodyPtr = nullptr;
    size_t bodyLen = 0;
    skia_rs_ganesh_gl_gpu_mipmap_program_sksl_body(progIdx, /*is_fragment=*/false, &bodyPtr, &bodyLen);
    vshaderTxt.append(reinterpret_cast<const char*>(bodyPtr), bodyLen);

    SkString fshaderTxt;
    if (shaderCaps->fNoPerspectiveInterpolationSupport) {
        if (const char* extension = shaderCaps->noperspectiveInterpolationExtensionString()) {
            fshaderTxt.appendf("#extension %s : require\n", extension);
        }
    }
    for (int i = 0; i < numTaps; ++i) {
        vTexCoords[i].setTypeModifier(GrShaderVar::TypeModifier::In);
        vTexCoords[i].appendDecl(shaderCaps, &fshaderTxt);
        fshaderTxt.append(";");
    }
    uTexture.appendDecl(shaderCaps, &fshaderTxt);
    fshaderTxt.append(";");
    skia_rs_ganesh_gl_gpu_mipmap_program_sksl_body(progIdx, /*is_fragment=*/true, &bodyPtr, &bodyLen);
    fshaderTxt.append(reinterpret_cast<const char*>(bodyPtr), bodyLen);

    std::string vertexSkSL{vshaderTxt.c_str(), vshaderTxt.size()};
    std::string fragmentSkSL{fshaderTxt.c_str(), fshaderTxt.size()};

    auto errorHandler = this->getContext()->priv().getShaderErrorHandler();
    SkSL::NativeShader glsl[kGrShaderTypeCount];
    SkSL::ProgramSettings settings;
    SkSL::Program::Interface interface;

    skgpu::SkSLToGLSL(shaderCaps,
                      vertexSkSL,
                      SkSL::ProgramKind::kVertex,
                      settings,
                      &glsl[kVertex_GrShaderType],
                      &interface,
                      errorHandler);
    GrGLuint vshader = GrGLCompileAndAttachShader(*fGLContext,
                                                  fMipmapPrograms[progIdx].fProgram,
                                                  GR_GL_VERTEX_SHADER,
                                                  glsl[kVertex_GrShaderType],
                                                  /*shaderWasCached=*/false,
                                                  fProgramCache->stats(),
                                                  errorHandler);
    SkASSERT(interface == SkSL::Program::Interface());
    if (!vshader) {
        cleanup_program(this, &fMipmapPrograms[progIdx].fProgram, nullptr, nullptr);
        return false;
    }

    skgpu::SkSLToGLSL(shaderCaps,
                      fragmentSkSL,
                      SkSL::ProgramKind::kFragment,
                      settings,
                      &glsl[kFragment_GrShaderType],
                      &interface,
                      errorHandler);
    GrGLuint fshader = GrGLCompileAndAttachShader(*fGLContext,
                                                  fMipmapPrograms[progIdx].fProgram,
                                                  GR_GL_FRAGMENT_SHADER,
                                                  glsl[kFragment_GrShaderType],
                                                  /*shaderWasCached=*/false,
                                                  fProgramCache->stats(),
                                                  errorHandler);
    SkASSERT(interface == SkSL::Program::Interface());
    if (!fshader) {
        cleanup_program(this, &fMipmapPrograms[progIdx].fProgram, &vshader, nullptr);
        return false;
    }

    const std::string* sksl[kGrShaderTypeCount] = {&vertexSkSL, &fragmentSkSL};
    GL_CALL(LinkProgram(fMipmapPrograms[progIdx].fProgram));
    if (!GrGLCheckLinkStatus(this,
                             fMipmapPrograms[progIdx].fProgram,
                             /*shaderWasCached=*/false,
                             errorHandler,
                             sksl,
                             glsl)) {
        cleanup_program(this, &fMipmapPrograms[progIdx].fProgram, &vshader, &fshader);
        return false;
    }

    GL_CALL_RET(fMipmapPrograms[progIdx].fTextureUniform,
                GetUniformLocation(fMipmapPrograms[progIdx].fProgram, "u_texture"));
    GL_CALL_RET(fMipmapPrograms[progIdx].fTexCoordXformUniform,
                GetUniformLocation(fMipmapPrograms[progIdx].fProgram, "u_texCoordXform"));
    GL_CALL(BindAttribLocation(fMipmapPrograms[progIdx].fProgram, 0, "a_vertex"));

    cleanup_program(this, nullptr, &vshader, &fshader);
    return true;
}

bool GrGLGpu::copySurfaceAsDraw(GrSurface* dst,
                                bool drawToMultisampleFBO,
                                GrSurface* src,
                                const SkIRect& srcRect,
                                const SkIRect& dstRect,
                                GrSamplerState::Filter filter) {
    auto* srcTex = static_cast<GrGLTexture*>(src->asTexture());
    if (!srcTex) {
        return false;
    }
    this->bindTexture(0, filter, skgpu::Swizzle::RGBA(), srcTex);
    if (auto* dstRT = static_cast<GrGLRenderTarget*>(dst->asRenderTarget())) {
        this->flushRenderTarget(dstRT, drawToMultisampleFBO);
    } else {
        auto* dstTex = static_cast<GrGLTexture*>(src->asTexture());
        SkASSERT(dstTex);
        SkASSERT(!drawToMultisampleFBO);
        if (!this->glCaps().isFormatRenderable(dstTex->format(), 1)) {
            return false;
        }
        this->bindSurfaceFBOForPixelOps(dst, 0, GR_GL_FRAMEBUFFER, kDst_TempFBOTarget);
        fHWBoundRenderTargetUniqueID.makeInvalid();
    }
    int progIdx = TextureToCopyProgramIdx(srcTex);
    if (!fCopyPrograms[progIdx].fProgram) {
        if (!this->createCopyProgram(srcTex)) {
            SkDebugf("Failed to create copy program.\n");
            return false;
        }
    }
    this->flushViewport(
            SkIRect::MakeSize(dst->dimensions()), dst->height(), kTopLeft_GrSurfaceOrigin);
    this->flushProgram(fCopyPrograms[progIdx].fProgram);
    fHWVertexArrayState.setVertexArrayID(this, 0);
    GrGLAttribArrayState* attribs = fHWVertexArrayState.bindInternalVertexArray(this);
    attribs->enableVertexArrays(this, 1);
    attribs->set(this,
                 0,
                 fCopyProgramArrayBuffer.get(),
                 kFloat2_GrVertexAttribType,
                 SkSLType::kFloat2,
                 2 * sizeof(GrGLfloat),
                 0);

    SkiaRsCopyAsDrawXforms xforms = skia_rs_ganesh_gl_gpu_compute_copy_as_draw_xforms(
            dst->width(),
            dst->height(),
            to_rs_irect(dstRect),
            src->width(),
            src->height(),
            to_rs_irect(srcRect),
            srcTex->textureType() == GrTextureType::kRectangle);

    GL_CALL(Uniform4f(fCopyPrograms[progIdx].fPosXformUniform,
                      xforms.pos_xform[0],
                      xforms.pos_xform[1],
                      xforms.pos_xform[2],
                      xforms.pos_xform[3]));
    GL_CALL(Uniform4f(fCopyPrograms[progIdx].fTexCoordXformUniform,
                      xforms.tex_coord_xform[0],
                      xforms.tex_coord_xform[1],
                      xforms.tex_coord_xform[2],
                      xforms.tex_coord_xform[3]));
    GL_CALL(Uniform1i(fCopyPrograms[progIdx].fTextureUniform, 0));

    this->flushBlendAndColorWrite(skgpu::BlendInfo(), skgpu::Swizzle::RGBA());
    this->flushConservativeRasterState(false);
    this->flushWireframeState(false);
    this->flushScissorTest(GrScissorTest::kDisabled);
    this->disableWindowRectangles();
    this->disableStencil();
    if (this->glCaps().srgbWriteControl()) {
        this->flushFramebufferSRGB(true);
    }
    GL_CALL(DrawArrays(GR_GL_TRIANGLE_STRIP, 0, 4));
    this->unbindSurfaceFBOForPixelOps(dst, 0, GR_GL_FRAMEBUFFER);
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
    return true;
}

void GrGLGpu::copySurfaceAsCopyTexSubImage(GrSurface* dst,
                                           GrSurface* src,
                                           const SkIRect& srcRect,
                                           const SkIPoint& dstPoint) {
    SkASSERT(can_copy_texsubimage(dst, src, this->glCaps()));
    this->bindSurfaceFBOForPixelOps(src, 0, GR_GL_FRAMEBUFFER, kSrc_TempFBOTarget);
    GrGLTexture* dstTex = static_cast<GrGLTexture*>(dst->asTexture());
    SkASSERT(dstTex);
    fHWBoundRenderTargetUniqueID.makeInvalid();

    this->bindTextureToScratchUnit(dstTex->target(), dstTex->textureID());
    GL_CALL(CopyTexSubImage2D(dstTex->target(),
                              0,
                              dstPoint.fX,
                              dstPoint.fY,
                              srcRect.fLeft,
                              srcRect.fTop,
                              srcRect.width(),
                              srcRect.height()));
    this->unbindSurfaceFBOForPixelOps(src, 0, GR_GL_FRAMEBUFFER);
    SkIRect dstRect =
            SkIRect::MakeXYWH(dstPoint.fX, dstPoint.fY, srcRect.width(), srcRect.height());
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

bool GrGLGpu::copySurfaceAsBlitFramebuffer(GrSurface* dst,
                                           GrSurface* src,
                                           const SkIRect& srcRect,
                                           const SkIRect& dstRect,
                                           GrSamplerState::Filter filter) {
    SkASSERT(can_blit_framebuffer_for_copy_surface(dst, src, srcRect, dstRect, this->glCaps()));
    if (dst == src && SkIRect::Intersects(dstRect, srcRect)) {
        return false;
    }

    this->bindSurfaceFBOForPixelOps(dst, 0, GR_GL_DRAW_FRAMEBUFFER, kDst_TempFBOTarget);
    this->bindSurfaceFBOForPixelOps(src, 0, GR_GL_READ_FRAMEBUFFER, kSrc_TempFBOTarget);
    fHWBoundRenderTargetUniqueID.makeInvalid();

    this->flushScissorTest(GrScissorTest::kDisabled);
    this->disableWindowRectangles();

    GL_CALL(BlitFramebuffer(srcRect.fLeft,
                            srcRect.fTop,
                            srcRect.fRight,
                            srcRect.fBottom,
                            dstRect.fLeft,
                            dstRect.fTop,
                            dstRect.fRight,
                            dstRect.fBottom,
                            GR_GL_COLOR_BUFFER_BIT,
                            filter_to_gl_mag_filter(filter)));
    this->unbindSurfaceFBOForPixelOps(dst, 0, GR_GL_DRAW_FRAMEBUFFER);
    this->unbindSurfaceFBOForPixelOps(src, 0, GR_GL_READ_FRAMEBUFFER);

    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
    return true;
}

bool GrGLGpu::onRegenerateMipMapLevels(GrTexture* texture) {
    using RegenerateMipmapType = GrGLCaps::RegenerateMipmapType;

    auto glTex = static_cast<GrGLTexture*>(texture);
    if (GR_GL_TEXTURE_2D != glTex->target()) {
        return false;
    }
    GrGLFormat format = glTex->format();
    if (!this->glCaps().doManualMipmapping() || !this->glCaps().isFormatRenderable(format, 1)) {
        GrGLenum target = glTex->target();
        this->bindTextureToScratchUnit(target, glTex->textureID());
        GL_CALL(GenerateMipmap(glTex->target()));
        return true;
    }

    int width = texture->width();
    int height = texture->height();
    int levelCount = SkMipmap::ComputeLevelCount(width, height) + 1;
    SkASSERT(levelCount == texture->maxMipmapLevel() + 1);

    if (0 == fTempDstFBOID) {
        GL_CALL(GenFramebuffers(1, &fTempDstFBOID));
    }
    this->bindFramebuffer(GR_GL_FRAMEBUFFER, fTempDstFBOID);
    fHWBoundRenderTargetUniqueID.makeInvalid();

    this->setTextureUnit(0);
    this->bindTexture(0, GrSamplerState::Filter::kLinear, skgpu::Swizzle::RGBA(), glTex);

    if (!fMipmapProgramArrayBuffer) {
        static const GrGLfloat vdata[] = {0, 0, 0, 1, 1, 0, 1, 1};
        fMipmapProgramArrayBuffer = GrGLBuffer::Make(
                this, sizeof(vdata), GrGpuBufferType::kVertex, kStatic_GrAccessPattern);
        if (!fMipmapProgramArrayBuffer ||
            !fMipmapProgramArrayBuffer->updateData(
                    vdata, /*offset=*/0, sizeof(vdata), /*preserve=*/false)) {
            fMipmapProgramArrayBuffer.reset();
            return false;
        }
    }

    fHWVertexArrayState.setVertexArrayID(this, 0);
    GrGLAttribArrayState* attribs = fHWVertexArrayState.bindInternalVertexArray(this);
    attribs->enableVertexArrays(this, 1);
    attribs->set(this,
                 0,
                 fMipmapProgramArrayBuffer.get(),
                 kFloat2_GrVertexAttribType,
                 SkSLType::kFloat2,
                 2 * sizeof(GrGLfloat),
                 0);

    this->flushBlendAndColorWrite(skgpu::BlendInfo(), skgpu::Swizzle::RGBA());
    this->flushScissorTest(GrScissorTest::kDisabled);
    this->disableWindowRectangles();
    this->disableStencil();

    width = texture->width();
    height = texture->height();

    std::unique_ptr<GrSemaphore> semaphore;
    for (GrGLint level = 1; level < levelCount; ++level) {
        int progIdx = TextureSizeToMipmapProgramIdx(width, height);
        if (!fMipmapPrograms[progIdx].fProgram) {
            if (!this->createMipmapProgram(progIdx)) {
                SkDebugf("Failed to create mipmap program.\n");
                glTex->textureParamsModified();
                return false;
            }
        }
        this->flushProgram(fMipmapPrograms[progIdx].fProgram);

        if (this->glCaps().regenerateMipmapType() == RegenerateMipmapType::kBasePlusSync &&
            level > 1) {
            this->waitSemaphore(semaphore.get());
            semaphore.reset();
        }

        float xform[4];
        skia_rs_ganesh_gl_gpu_compute_mipmap_texcoord_xform(width, height, xform);
        GL_CALL(Uniform4f(fMipmapPrograms[progIdx].fTexCoordXformUniform,
                          xform[0],
                          xform[1],
                          xform[2],
                          xform[3]));
        GL_CALL(Uniform1i(fMipmapPrograms[progIdx].fTextureUniform, 0));

        SkASSERT(this->glCaps().mipmapLevelControlSupport());
        GL_CALL(TexParameteri(GR_GL_TEXTURE_2D, GR_GL_TEXTURE_BASE_LEVEL, level - 1));
        if (this->glCaps().regenerateMipmapType() == RegenerateMipmapType::kBasePlusMaxLevel) {
            GL_CALL(TexParameteri(GR_GL_TEXTURE_2D, GR_GL_TEXTURE_MAX_LEVEL, level - 1));
        }

        GL_CALL(FramebufferTexture2D(
                GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_TEXTURE_2D, glTex->textureID(), level));

        width = std::max(1, width / 2);
        height = std::max(1, height / 2);
        this->flushViewport(SkIRect::MakeWH(width, height), height, kTopLeft_GrSurfaceOrigin);

        GL_CALL(DrawArrays(GR_GL_TRIANGLE_STRIP, 0, 4));

        if (this->glCaps().regenerateMipmapType() == RegenerateMipmapType::kBasePlusSync &&
            level < levelCount - 1) {
            semaphore = this->makeSemaphore(true);
            this->insertSemaphore(semaphore.get());
        }
    }

    GL_CALL(FramebufferTexture2D(
            GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_TEXTURE_2D, 0, 0));

    GrGLTextureParameters::NonsamplerState nonsamplerState = glTex->parameters()->nonsamplerState();
    SkiaRsManualMipmapPostLevels postLevels =
            skia_rs_ganesh_gl_gpu_plan_manual_mipmap_post_levels(
                    levelCount, static_cast<uint32_t>(this->glCaps().regenerateMipmapType()));
    nonsamplerState.fBaseMipMapLevel = postLevels.base_mipmap_level;
    if (postLevels.update_max_mipmap_level) {
        nonsamplerState.fMaxMipmapLevel = postLevels.max_mipmap_level;
    }
    glTex->parameters()->set(nullptr, nonsamplerState, fResetTimestampForTextureParameters);

    return true;
}

void GrGLGpu::xferBarrier(GrRenderTarget* rt, GrXferBarrierType type) {
    SkASSERT(type);
    switch (type) {
        case kTexture_GrXferBarrierType: {
            GrGLRenderTarget* glrt = static_cast<GrGLRenderTarget*>(rt);
            SkASSERT(glrt->asTexture());
            SkASSERT(!glrt->isFBO0(/*multisample=*/false));
            if (glrt->requiresManualMSAAResolve()) {
                return;
            }
            SkASSERT(this->caps()->textureBarrierSupport());
            GL_CALL(TextureBarrier());
            return;
        }
        case kBlend_GrXferBarrierType:
            SkASSERT(GrCaps::kAdvanced_BlendEquationSupport ==
                     this->caps()->blendEquationSupport());
            GL_CALL(BlendBarrier());
            return;
        default:
            break;
    }
}

GrBackendTexture GrGLGpu::onCreateBackendTexture(SkISize dimensions,
                                                 const GrBackendFormat& format,
                                                 GrRenderable renderable,
                                                 skgpu::Mipmapped mipmapped,
                                                 GrProtected isProtected,
                                                 std::string_view label) {
    this->handleDirtyContext();
    if (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent()) {
        return {};
    }

    GrGLFormat glFormat = GrBackendFormats::AsGLFormat(format);
    if (glFormat == GrGLFormat::kUnknown) {
        return {};
    }

    int numMipLevels = 1;
    if (mipmapped == skgpu::Mipmapped::kYes) {
        numMipLevels = SkMipmap::ComputeLevelCount(dimensions) + 1;
    }

    SkASSERT(!GrGLFormatIsCompressed(glFormat));

    GrGLTextureInfo info;
    GrGLTextureParameters::SamplerOverriddenState initialState;
    info.fTarget = skia_rs_ganesh_gl_gpu_plan_create_texture_target(
            static_cast<uint32_t>(format.textureType()),
            mipmapped == skgpu::Mipmapped::kYes ? 2 : 1,
            this->glCaps().rectangleTextureSupport());
    if (info.fTarget == 0) {
        return {};
    }
    info.fProtected = skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                       this->glCaps().strictProtectedness());
    info.fFormat = GrGLFormatToEnum(glFormat);
    info.fID = this->createTexture(dimensions,
                                   glFormat,
                                   info.fTarget,
                                   renderable,
                                   &initialState,
                                   numMipLevels,
                                   info.fProtected,
                                   label);
    if (!info.fID) {
        return {};
    }

    this->bindTextureToScratchUnit(info.fTarget, 0);

    auto parameters = sk_make_sp<GrGLTextureParameters>();
    parameters->set(&initialState,
                    GrGLTextureParameters::NonsamplerState(),
                    fResetTimestampForTextureParameters);

    return GrBackendTextures::MakeGL(
            dimensions.width(), dimensions.height(), mipmapped, info, std::move(parameters), label);
}

bool GrGLGpu::onClearBackendTexture(const GrBackendTexture& backendTexture,
                                    sk_sp<skgpu::RefCntedCallback> finishedCallback,
                                    std::array<float, 4> color) {
    this->handleDirtyContext();

    GrGLTextureInfo info;
    SkAssertResult(GrBackendTextures::GetGLTextureInfo(backendTexture, &info));

    int numMipLevels = 1;
    if (backendTexture.hasMipmaps()) {
        numMipLevels =
                SkMipmap::ComputeLevelCount(backendTexture.width(), backendTexture.height()) + 1;
    }

    GrGLFormat glFormat = GrGLFormatFromGLEnum(info.fFormat);
    this->bindTextureToScratchUnit(info.fTarget, info.fID);

    if (numMipLevels && this->glCaps().mipmapLevelControlSupport()) {
        auto params = get_gl_texture_params(backendTexture);
        GrGLTextureParameters::NonsamplerState nonsamplerState = params->nonsamplerState();
        if (params->nonsamplerState().fBaseMipMapLevel != 0) {
            GL_CALL(TexParameteri(info.fTarget, GR_GL_TEXTURE_BASE_LEVEL, 0));
            nonsamplerState.fBaseMipMapLevel = 0;
        }
        if (params->nonsamplerState().fMaxMipmapLevel != (numMipLevels - 1)) {
            GL_CALL(TexParameteri(info.fTarget, GR_GL_TEXTURE_MAX_LEVEL, numMipLevels - 1));
            nonsamplerState.fBaseMipMapLevel = numMipLevels - 1;
        }
        params->set(nullptr, nonsamplerState, fResetTimestampForTextureParameters);
    }

    uint32_t levelMask = (1 << numMipLevels) - 1;
    bool result = this->uploadColorToTex(
            glFormat, backendTexture.dimensions(), info.fTarget, color, levelMask);
    this->bindTextureToScratchUnit(info.fTarget, 0);
    return result;
}

void GrGLGpu::onDeleteBackendTexture(const GrBackendTexture& tex) {
    SkASSERT(GrBackendApi::kOpenGL == tex.backend());
    GrGLTextureInfo info;
    if (GrBackendTextures::GetGLTextureInfo(tex, &info)) {
        GL_CALL(DeleteTextures(1, &info.fID));
    }
}

bool GrGLGpu::compile(const GrProgramDesc& desc, const GrProgramInfo& programInfo) {
    GrThreadSafePipelineBuilder::Stats::ProgramCacheResult stat;
    sk_sp<GrGLProgram> tmp =
            fProgramCache->findOrCreateProgram(this->getContext(), desc, programInfo, &stat);
    if (!tmp) {
        return false;
    }
    return stat != GrThreadSafePipelineBuilder::Stats::ProgramCacheResult::kHit;
}

#if defined(GPU_TEST_UTILS)

bool GrGLGpu::isTestingOnlyBackendTexture(const GrBackendTexture& tex) const {
    SkASSERT(GrBackendApi::kOpenGL == tex.backend());
    GrGLTextureInfo info;
    if (!GrBackendTextures::GetGLTextureInfo(tex, &info)) {
        return false;
    }
    GrGLboolean result;
    GL_CALL_RET(result, IsTexture(info.fID));
    return (GR_GL_TRUE == result);
}

GrBackendRenderTarget GrGLGpu::createTestingOnlyBackendRenderTarget(SkISize dimensions,
                                                                    GrColorType colorType,
                                                                    int sampleCnt,
                                                                    GrProtected isProtected) {
    if (dimensions.width() > this->caps()->maxRenderTargetSize() ||
        dimensions.height() > this->caps()->maxRenderTargetSize()) {
        return {};
    }
    if (isProtected == GrProtected::kYes && !this->glCaps().supportsProtectedContent()) {
        return {};
    }

    this->handleDirtyContext();
    auto format = this->glCaps().getFormatFromColorType(colorType);
    sampleCnt = this->glCaps().getRenderTargetSampleCount(sampleCnt, format);
    uint32_t storageKind = skia_rs_ganesh_gl_gpu_plan_testing_rt_storage(
            sampleCnt,
            this->glCaps().usesMSAARenderBuffers(),
            static_cast<uint32_t>(format),
            this->glCaps().getRenderbufferInternalFormat(GrGLFormat::kBGRA8));
    if (storageKind == 0) {
        return {};
    }
    bool useTexture = (storageKind == 2);

    bool avoidStencil = this->glCaps().avoidStencilBuffers();
    int sFormatIdx = -1;
    if (!avoidStencil) {
        sFormatIdx = this->getCompatibleStencilIndex(format);
        if (sFormatIdx < 0) {
            return {};
        }
    }
    GrGLuint colorID = 0;
    GrGLuint stencilID = 0;
    GrGLFramebufferInfo info;
    info.fFBOID = 0;
    info.fFormat = GrGLFormatToEnum(format);
    info.fProtected = skgpu::Protected(isProtected == skgpu::Protected::kYes ||
                                       this->glCaps().strictProtectedness());

    auto deleteIDs = [&](bool saveFBO = false) {
        if (colorID) {
            if (useTexture) {
                GL_CALL(DeleteTextures(1, &colorID));
            } else {
                GL_CALL(DeleteRenderbuffers(1, &colorID));
            }
        }
        if (stencilID) {
            GL_CALL(DeleteRenderbuffers(1, &stencilID));
        }
        if (!saveFBO && info.fFBOID) {
            this->deleteFramebuffer(info.fFBOID);
        }
    };

    if (useTexture) {
        GL_CALL(GenTextures(1, &colorID));
    } else {
        GL_CALL(GenRenderbuffers(1, &colorID));
    }
    if (!colorID) {
        deleteIDs();
        return {};
    }

    if (!avoidStencil) {
        GL_CALL(GenRenderbuffers(1, &stencilID));
        if (!stencilID) {
            deleteIDs();
            return {};
        }
    }

    GL_CALL(GenFramebuffers(1, &info.fFBOID));
    if (!info.fFBOID) {
        deleteIDs();
        return {};
    }

    this->invalidateBoundRenderTarget();
    this->bindFramebuffer(GR_GL_FRAMEBUFFER, info.fFBOID);
    if (useTexture) {
        GrGLTextureParameters::SamplerOverriddenState initialState;
        colorID = this->createTexture(dimensions,
                                      format,
                                      GR_GL_TEXTURE_2D,
                                      GrRenderable::kYes,
                                      &initialState,
                                      1,
                                      info.fProtected,
                                      /*label=*/"Skia");
        if (!colorID) {
            deleteIDs();
            return {};
        }
        if (sampleCnt == 1) {
            GL_CALL(FramebufferTexture2D(
                    GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_TEXTURE_2D, colorID, 0));
        } else {
            GL_CALL(FramebufferTexture2DMultisample(GR_GL_FRAMEBUFFER,
                                                    GR_GL_COLOR_ATTACHMENT0,
                                                    GR_GL_TEXTURE_2D,
                                                    colorID,
                                                    0,
                                                    sampleCnt));
        }
    } else {
        GrGLenum renderBufferFormat = this->glCaps().getRenderbufferInternalFormat(format);
        GL_CALL(BindRenderbuffer(GR_GL_RENDERBUFFER, colorID));
        if (sampleCnt == 1) {
            GL_CALL(RenderbufferStorage(
                    GR_GL_RENDERBUFFER, renderBufferFormat, dimensions.width(), dimensions.height()));
        } else if (!this->renderbufferStorageMSAA(this->glContext(),
                                                  sampleCnt,
                                                  renderBufferFormat,
                                                  dimensions.width(),
                                                  dimensions.height())) {
            deleteIDs();
            return {};
        }
        GL_CALL(FramebufferRenderbuffer(
                GR_GL_FRAMEBUFFER, GR_GL_COLOR_ATTACHMENT0, GR_GL_RENDERBUFFER, colorID));
    }
    if (!avoidStencil) {
        GL_CALL(BindRenderbuffer(GR_GL_RENDERBUFFER, stencilID));
        auto stencilBufferFormat = this->glCaps().stencilFormats()[sFormatIdx];
        if (sampleCnt == 1) {
            GL_CALL(RenderbufferStorage(GR_GL_RENDERBUFFER,
                                        GrGLFormatToEnum(stencilBufferFormat),
                                        dimensions.width(),
                                        dimensions.height()));
        } else if (!this->renderbufferStorageMSAA(this->glContext(),
                                                  sampleCnt,
                                                  GrGLFormatToEnum(stencilBufferFormat),
                                                  dimensions.width(),
                                                  dimensions.height())) {
            deleteIDs();
            return {};
        }
        GL_CALL(FramebufferRenderbuffer(
                GR_GL_FRAMEBUFFER, GR_GL_STENCIL_ATTACHMENT, GR_GL_RENDERBUFFER, stencilID));
        if (GrGLFormatIsPackedDepthStencil(this->glCaps().stencilFormats()[sFormatIdx])) {
            GL_CALL(FramebufferRenderbuffer(
                    GR_GL_FRAMEBUFFER, GR_GL_DEPTH_ATTACHMENT, GR_GL_RENDERBUFFER, stencilID));
        }
    }

    this->bindFramebuffer(GR_GL_FRAMEBUFFER, 0);
    deleteIDs(/*saveFBO=*/true);

    this->bindFramebuffer(GR_GL_FRAMEBUFFER, info.fFBOID);
    GrGLenum status;
    GL_CALL_RET(status, CheckFramebufferStatus(GR_GL_FRAMEBUFFER));
    if (GR_GL_FRAMEBUFFER_COMPLETE != status) {
        this->deleteFramebuffer(info.fFBOID);
        return {};
    }

    int stencilBits = 0;
    if (!avoidStencil) {
        stencilBits = SkToInt(GrGLFormatStencilBits(this->glCaps().stencilFormats()[sFormatIdx]));
    }

    GrBackendRenderTarget beRT = GrBackendRenderTargets::MakeGL(
            dimensions.width(), dimensions.height(), sampleCnt, stencilBits, info);
    SkASSERT(this->caps()->areColorTypeAndFormatCompatible(colorType, beRT.getBackendFormat()));
    return beRT;
}

void GrGLGpu::deleteTestingOnlyBackendRenderTarget(const GrBackendRenderTarget& backendRT) {
    SkASSERT(GrBackendApi::kOpenGL == backendRT.backend());
    GrGLFramebufferInfo info;
    if (GrBackendRenderTargets::GetGLFramebufferInfo(backendRT, &info)) {
        if (info.fFBOID) {
            this->deleteFramebuffer(info.fFBOID);
        }
    }
}
#endif

GrGLAttribArrayState* GrGLGpu::HWVertexArrayState::bindInternalVertexArray(GrGLGpu* gpu,
                                                                           const GrBuffer* ibuf) {
    SkASSERT(!ibuf || ibuf->isCpuBuffer() || !static_cast<const GrGpuBuffer*>(ibuf)->isMapped());
    GrGLAttribArrayState* attribState;

    if (gpu->glCaps().isCoreProfile()) {
        if (!fCoreProfileVertexArray) {
            GrGLuint arrayID;
            GR_GL_CALL(gpu->glInterface(), GenVertexArrays(1, &arrayID));
            int attrCount = gpu->glCaps().maxVertexAttributes();
            fCoreProfileVertexArray = std::make_unique<GrGLVertexArray>(arrayID, attrCount);
        }
        if (ibuf) {
            attribState = fCoreProfileVertexArray->bindWithIndexBuffer(gpu, ibuf);
        } else {
            attribState = fCoreProfileVertexArray->bind(gpu);
        }
    } else {
        if (ibuf) {
            gpu->bindBuffer(GrGpuBufferType::kIndex, ibuf);
        } else {
            this->setVertexArrayID(gpu, 0);
        }
        int attrCount = gpu->glCaps().maxVertexAttributes();
        if (fDefaultVertexArrayAttribState.count() != attrCount) {
            fDefaultVertexArrayAttribState.resize(attrCount);
        }
        attribState = &fDefaultVertexArrayAttribState;
    }
    return attribState;
}

void GrGLGpu::addFinishedCallback(skgpu::AutoCallback callback,
                                  std::optional<GrTimerQuery> timerQuery) {
    GrGLint glQuery = timerQuery ? static_cast<GrGLint>(timerQuery->query) : 0;
    fFinishCallbacks.add(std::move(callback), glQuery);
}

void GrGLGpu::flush(FlushType flushType) {
    if (fNeedsGLFlush || flushType == FlushType::kForce) {
        GL_CALL(Flush());
        fNeedsGLFlush = false;
    }
}

void GrGLGpu::prepareSurfacesForBackendAccessAndStateUpdates(
        SkSpan<GrSurfaceProxy*> proxies,
        SkSurfaces::BackendSurfaceAccess access,
        const skgpu::MutableTextureState* newState) {
    SkASSERT(!newState);
    if (proxies.size() == 1 && proxies[0]->asRenderTargetProxy() &&
        proxies[0]->asRenderTargetProxy()->glRTFBOIDIs0() &&
        access == SkSurfaces::BackendSurfaceAccess::kPresent &&
        this->glCaps().bindDefaultFramebufferOnPresent()) {
        this->bindFramebuffer(GR_GL_DRAW_FRAMEBUFFER, 0);
    }
}

bool GrGLGpu::onSubmitToGpu(const GrSubmitInfo& info) {
    SkiaRsSubmitToGpuPlan plan = skia_rs_ganesh_gl_gpu_plan_submit_to_gpu(
            info.fSync == GrSyncCpu::kYes,
            !fFinishCallbacks.empty(),
            this->glCaps().fenceSyncSupport(),
            this->glCaps().skipErrorChecks());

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
    if (fStagingBufferManager) {
        fStagingBufferManager->detachBuffers();
    }
}

void GrGLGpu::submit(GrOpsRenderPass* renderPass) {
    SkASSERT(fCachedOpsRenderPass.get() == renderPass);
    fCachedOpsRenderPass->reset();
}

[[nodiscard]] GrGLsync GrGLGpu::insertSync() {
    GrGLsync sync = nullptr;
    switch (this->glCaps().fenceType()) {
        case GrGLCaps::FenceType::kNone:
            return nullptr;
        case GrGLCaps::FenceType::kNVFence: {
            static_assert(sizeof(GrGLsync) >= sizeof(GrGLuint));
            GrGLuint fence = 0;
            GL_CALL(GenFences(1, &fence));
            GL_CALL(SetFence(fence, GR_GL_ALL_COMPLETED));
            sync = reinterpret_cast<GrGLsync>(static_cast<intptr_t>(fence));
            break;
        }
        case GrGLCaps::FenceType::kSyncObject: {
            GL_CALL_RET(sync, FenceSync(GR_GL_SYNC_GPU_COMMANDS_COMPLETE, 0));
            break;
        }
    }
    this->setNeedsFlush();
    return sync;
}

bool GrGLGpu::testSync(GrGLsync sync) {
    switch (this->glCaps().fenceType()) {
        case GrGLCaps::FenceType::kNone:
            SK_ABORT("Testing sync without sync support.");
            return false;
        case GrGLCaps::FenceType::kNVFence: {
            GrGLuint nvFence = static_cast<GrGLuint>(reinterpret_cast<intptr_t>(sync));
            GrGLboolean result;
            GL_CALL_RET(result, TestFence(nvFence));
            return result == GR_GL_TRUE;
        }
        case GrGLCaps::FenceType::kSyncObject: {
            constexpr GrGLbitfield kFlags = 0;
            GrGLenum result;
#if defined(__EMSCRIPTEN__) && __EMSCRIPTEN_major__ < 5
            GL_CALL_RET(result, ClientWaitSync(sync, kFlags, 0, 0));
#else
            GL_CALL_RET(result, ClientWaitSync(sync, kFlags, 0));
#endif
            return skia_rs_ganesh_gl_gpu_sync_object_wait_signaled(result);
        }
    }
    SkUNREACHABLE;
}

void GrGLGpu::deleteSync(GrGLsync sync) {
    switch (this->glCaps().fenceType()) {
        case GrGLCaps::FenceType::kNone:
            SK_ABORT("Deleting sync without sync support.");
            break;
        case GrGLCaps::FenceType::kNVFence: {
            GrGLuint nvFence = SkToUInt(reinterpret_cast<intptr_t>(sync));
            GL_CALL(DeleteFences(1, &nvFence));
            break;
        }
        case GrGLCaps::FenceType::kSyncObject:
            GL_CALL(DeleteSync(sync));
            break;
    }
}

[[nodiscard]] std::unique_ptr<GrSemaphore> GrGLGpu::makeSemaphore(bool isOwned) {
    SkASSERT(this->caps()->semaphoreSupport());
    return GrGLSemaphore::Make(this, isOwned);
}

std::unique_ptr<GrSemaphore> GrGLGpu::wrapBackendSemaphore(const GrBackendSemaphore&,
                                                           GrSemaphoreWrapType,
                                                           GrWrapOwnership) {
    SK_ABORT("Unsupported");
}

void GrGLGpu::insertSemaphore(GrSemaphore* semaphore) {
    SkASSERT(semaphore);
    GrGLSemaphore* glSem = static_cast<GrGLSemaphore*>(semaphore);
    GrGLsync sync;
    GL_CALL_RET(sync, FenceSync(GR_GL_SYNC_GPU_COMMANDS_COMPLETE, 0));
    glSem->setSync(sync);
    this->setNeedsFlush();
}

void GrGLGpu::waitSemaphore(GrSemaphore* semaphore) {
    SkASSERT(semaphore);
    GrGLSemaphore* glSem = static_cast<GrGLSemaphore*>(semaphore);
#if defined(__EMSCRIPTEN__) && __EMSCRIPTEN_major__ < 5
    constexpr auto kLo = SkTo<GrGLuint>(GR_GL_TIMEOUT_IGNORED & 0xFFFFFFFFull);
    constexpr auto kHi = SkTo<GrGLuint>(GR_GL_TIMEOUT_IGNORED >> 32);
    GL_CALL(WaitSync(glSem->sync(), 0, kLo, kHi));
#else
    GL_CALL(WaitSync(glSem->sync(), 0, GR_GL_TIMEOUT_IGNORED));
#endif
}

void GrGLGpu::forcefullyFlushQueries() {
    if (!fHasUnflushedQueries) {
        return;
    }
    if (skia_rs_ganesh_gl_gpu_should_use_sync_for_query_flush(
                static_cast<uint32_t>(this->glCaps().fenceType()))) {
        GrGLsync sync;
        GL_CALL_RET(sync, FenceSync(GR_GL_SYNC_GPU_COMMANDS_COMPLETE, 0));
        if (sync) {
#if defined(__EMSCRIPTEN__) && __EMSCRIPTEN_major__ < 5
            GL_CALL(ClientWaitSync(sync, GR_GL_SYNC_FLUSH_COMMANDS_BIT, 0, 0));
#else
            GL_CALL(ClientWaitSync(sync, GR_GL_SYNC_FLUSH_COMMANDS_BIT, 0));
#endif
            GL_CALL(DeleteSync(sync));
            fHasUnflushedQueries = false;
            return;
        }
    }

    GL_CALL(Finish());
    fHasUnflushedQueries = false;
}

std::optional<GrTimerQuery> GrGLGpu::startTimerQuery() {
    if (glCaps().timerQueryType() == GrGLCaps::TimerQueryType::kNone) {
        return {};
    }
    GrGLuint glQuery;
    GL_CALL(GenQueries(1, &glQuery));
    if (!glQuery) {
        return {};
    }
    if (glCaps().timerQueryType() == GrGLCaps::TimerQueryType::kDisjoint) {
        GrGLint _;
        GR_GL_GetIntegerv(this->glInterface(), GR_GL_GPU_DISJOINT, &_);
    }
    GL_CALL(BeginQuery(GR_GL_TIME_ELAPSED, glQuery));
    fHasUnflushedQueries = true;
    return GrTimerQuery{glQuery};
}

void GrGLGpu::endTimerQuery(const GrTimerQuery& timerQuery) {
    SkASSERT(glCaps().timerQueryType() != GrGLCaps::TimerQueryType::kNone);
    SkASSERT(SkToUInt(timerQuery.query));
    GL_CALL(EndQuery(GR_GL_TIME_ELAPSED));
    fHasUnflushedQueries = true;
}

uint64_t GrGLGpu::getTimerQueryResult(GrGLuint query) {
    SkASSERT(glCaps().timerQueryType() != GrGLCaps::TimerQueryType::kNone);
    SkASSERT(query);

    GrGLuint available;
    GL_CALL(GetQueryObjectuiv(query, GR_GL_QUERY_RESULT_AVAILABLE, &available));
    if (!available) {
        SkDebugf("GL timer query is not available.\n");
    }

    GrGLint disjoint = 0;
    if (glCaps().timerQueryType() == GrGLCaps::TimerQueryType::kDisjoint) {
        GR_GL_GetIntegerv(this->glInterface(), GR_GL_GPU_DISJOINT, &disjoint);
        if (disjoint) {
            SkDebugf("GL timer query ignored because of disjoint event.\n");
        }
    }

    uint64_t result = 0;
    if (skia_rs_ganesh_gl_gpu_should_read_timer_query_result(
                available, static_cast<uint32_t>(glCaps().timerQueryType()), disjoint)) {
        GR_GL_GetQueryObjectui64v(this->glInterface(), query, GR_GL_QUERY_RESULT, &result);
    }
    GL_CALL(DeleteQueries(1, &query));
    return result;
}

void GrGLGpu::checkFinishedCallbacks() { fFinishCallbacks.check(); }

void GrGLGpu::finishOutstandingGpuWork() { GL_CALL(Finish()); }

void GrGLGpu::clearErrorsAndCheckForOOM() {
    while (this->getErrorAndCheckForOOM() != GR_GL_NO_ERROR) {
    }
}

GrGLenum GrGLGpu::getErrorAndCheckForOOM() {
#if GR_GL_CHECK_ERROR
    if (this->glInterface()->checkAndResetOOMed()) {
        this->setOOMed();
    }
#endif
    GrGLenum error = this->fGLContext->glInterface()->fFunctions.fGetError();
    if (error == GR_GL_OUT_OF_MEMORY) {
        this->setOOMed();
    }
    return error;
}

std::unique_ptr<GrSemaphore> GrGLGpu::prepareTextureForCrossContextUsage(GrTexture*) {
    std::unique_ptr<GrSemaphore> semaphore = this->makeSemaphore(true);
    SkASSERT(semaphore);
    this->insertSemaphore(semaphore.get());
    this->flush(FlushType::kForce);
    return semaphore;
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
    GL_CALL_RET(str, GetString(GR_GL_VERSION));
    writer->appendCString("GL_VERSION", (const char*)(str));
    GL_CALL_RET(str, GetString(GR_GL_RENDERER));
    writer->appendCString("GL_RENDERER", (const char*)(str));
    GL_CALL_RET(str, GetString(GR_GL_VENDOR));
    writer->appendCString("GL_VENDOR", (const char*)(str));
    GL_CALL_RET(str, GetString(GR_GL_SHADING_LANGUAGE_VERSION));
    writer->appendCString("GL_SHADING_LANGUAGE_VERSION", (const char*)(str));

    writer->appendName("extensions");
    glInterface()->fExtensions.dumpJSON(writer);

    writer->endObject();
}
#endif
