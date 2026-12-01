/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.14 (`skia-rs-ganesh-vk-core`):
//   - src/gpu/ganesh/vk/GrVkBackendSemaphore.cpp
//   - src/gpu/ganesh/vk/GrVkBackendSurface.cpp
//   - src/gpu/ganesh/vk/GrVkTypesPriv.cpp
//   - src/gpu/ganesh/vk/GrVkUtil.cpp
//   - src/gpu/ganesh/vk/GrVkCaps.cpp

#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSize.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/ganesh/GrBackendSemaphore.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/vk/GrVkBackendSemaphore.h"
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "include/gpu/ganesh/vk/GrVkTypes.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ganesh/GrBackendSemaphorePriv.h"
#include "src/gpu/ganesh/GrBackendSurfacePriv.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/TestFormatColorTypeCombination.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkGpu.h"
#include "src/gpu/ganesh/vk/GrVkImage.h"
#include "src/gpu/ganesh/vk/GrVkRenderPass.h"
#include "src/gpu/ganesh/vk/GrVkRenderTarget.h"
#include "src/gpu/ganesh/vk/GrVkSampler.h"
#include "src/gpu/ganesh/vk/GrVkTexture.h"
#include "src/gpu/ganesh/vk/GrVkTypesPriv.h"
#include "src/gpu/ganesh/vk/GrVkUniformHandler.h"
#include "src/gpu/ganesh/vk/GrVkUtil.h"
#include "src/gpu/vk/VulkanMutableTextureStatePriv.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/codegen/SkSLNativeShader.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#ifdef SK_BUILD_FOR_ANDROID
#include <sys/system_properties.h>
#endif

namespace skgpu {
class ShaderErrorHandler;
}

namespace {

struct FfiVkImageSpecFields {
    uint32_t image_tiling;
    uint32_t format;
    uint32_t image_usage_flags;
    uint32_t sharing_mode;
};

struct FfiVkSurfaceInfoFields {
    uint32_t sample_count;
    uint32_t level_count;
    bool is_protected;
    uint32_t image_tiling;
    uint32_t format;
    uint32_t image_usage_flags;
    uint32_t sharing_mode;
};

struct FfiMakeTexture2DResult {
    uint32_t vk_format;
    bool clear_ycbcr;
};

struct FfiVkCapsInitInput {
    uint32_t vendor_id;
    uint32_t device_id;
    uint32_t driver_version;
    uint32_t max_vertex_input_attributes;
    bool standard_sample_locations;
    uint32_t max_image_dimension_2d;
    uint32_t max_push_constants_size;
    uint64_t optimal_buffer_copy_row_pitch_alignment;
    uint32_t max_descriptor_set_input_attachments;
    float max_sampler_anisotropy;
    uint32_t max_draw_indirect_count;
    uint32_t max_per_stage_descriptor_sampled_images;
    uint32_t max_per_stage_descriptor_samplers;

    bool feature_dual_src_blend;
    bool feature_draw_indirect_first_instance;
    bool feature_multi_draw_indirect;
    bool has_swapchain_ext;
    bool has_android_ahb_ext;
    bool has_ycbcr_conversion_feature;
    bool has_drm_format_modifier_ext;
    bool has_device_fault_feature;
    bool has_frame_boundary_feature;
    bool has_pipeline_cache_control_feature;
    bool has_conservative_raster_ext;
    bool has_blend_op_advanced_ext;
    bool blend_op_advanced_all_operations;
    bool blend_op_advanced_coherent_operations;

    bool has_lazy_memory;
    bool has_lazy_protected_memory;

    bool is_protected;
    bool allow_msaa_on_imagination;
    bool allow_discardable_msaa_on_imagination;
    int32_t max_cached_vulkan_secondary_command_buffers;
    bool disable_driver_correctness_workarounds;
    bool is_win;
    bool is_android;
    bool is_unix;
    int32_t android_api_version;
};

struct FfiVkCapsResolved {
    bool mipmap_support;
    bool aniso_support;
    bool npot_texture_tile_support;
    bool reuse_scratch_textures;
    bool reuse_scratch_buffers;
    bool gpu_tracing_support;
    bool oversized_stencil_support;
    bool draw_instanced_support;
    bool semaphore_support;
    bool backend_semaphore_support;
    bool finished_proc_async_callback_support;
    bool cross_context_texture_support;
    bool half_float_vertex_attribute_support;
    bool read_pixels_row_bytes_support;
    bool write_pixels_row_bytes_support;
    bool transfer_from_buffer_to_texture_support;
    bool transfer_from_surface_to_buffer_support;
    bool transfer_from_buffer_to_buffer_support;
    bool dynamic_state_array_gp_texture_support;
    bool texture_barrier_support;
    bool supports_ahardware_buffer_images;
    bool supports_protected_content;
    bool prefer_discardable_msaa_attachment;
    bool prefer_fullscreen_clears;
    bool discard_stencil_values_after_render_pass;
    bool clears_are_faster_than_loads;
    bool native_draw_indirect_support;
    int32_t max_vertex_attributes;
    bool sample_locations_support;
    bool conservative_raster_support;
    bool wireframe_support;
    int32_t max_render_target_size;
    int32_t max_texture_size;
    int32_t max_preferred_render_target_size;
    int32_t max_push_constants_size;
    size_t transfer_buffer_row_bytes_alignment;
    size_t buffer_map_threshold;
    uint32_t map_buffer_flags;
    uint32_t blend_equation_support;
    bool should_collapse_src_over_to_src_when_able;
    bool enforce_image_footprint_fits_in_32_bits;
    bool avoid_write_pixels_fast_path;

    bool shader_must_declare_fragment_front_facing;
    bool shader_flat_interpolation_support;
    bool shader_prefer_flat_interpolation;
    bool shader_sample_mask_support;
    bool shader_derivative_support;
    bool shader_explicit_texture_lod_support;
    bool shader_dual_source_blending_support;
    bool shader_integer_support;
    bool shader_nonsquare_matrix_support;
    bool shader_inverse_hyperbolic_support;
    bool shader_vertex_id_support;
    bool shader_infinity_support;
    bool shader_nonconstant_array_index_support;
    bool shader_bit_manipulation_support;
    bool shader_float_is_32_bits;
    bool shader_half_is_32_bits;
    int32_t shader_max_fragment_samplers;
    uint32_t shader_adv_blend_eq_interaction;
    bool shader_perlin_noise_rounding_fix;
    bool shader_atan2_implemented_as_atan_y_over_x;
    bool shader_rewrite_matrix_vector_multiply;
    bool shader_cannot_use_relaxed_precision_on_image_sample;

    bool must_sync_command_buffers_with_queue;
    bool sleep_after_lost_device_wait;
    bool should_always_use_dedicated_image_memory;
    bool avoid_update_buffers;
    bool supports_swapchain;
    bool supports_android_hwb_external_memory;
    bool supports_ycbcr_conversion;
    bool supports_drm_format_modifiers;
    bool supports_device_fault_info;
    bool supports_frame_boundary;
    bool supports_pipeline_creation_cache_control;
    bool prefer_primary_over_secondary_command_buffers;
    bool must_invalidate_primary_cmd_buffer_state_after_clear_attachments;
    bool gpu_only_buffers_more_performant;
    bool should_persistently_map_cpu_to_gpu_buffers;
    int32_t max_per_pool_cached_secondary_command_buffers;
    uint32_t max_input_attachment_descriptors;
    float max_sampler_anisotropy;
    bool must_load_full_image_with_discardable_msaa;
    bool supports_discardable_msaa_for_dmsaa;
    bool supports_memoryless_attachments;
    bool must_leak_descriptor_pool_on_error;
    uint32_t max_draw_indirect_draw_count;
};

struct FfiSampleCountsResult {
    int32_t counts[5];
    uint32_t len;
};

struct FfiVkColorTypeInfoSpec {
    uint32_t color_type;
    uint32_t transfer_color_type;
    uint32_t flags;
    uint16_t read_swizzle_key;
    uint16_t write_swizzle_key;
};

struct FfiCanCopySurfaceInput {
    bool dst_is_protected;
    bool src_is_protected;
    bool dst_is_rt;
    bool dst_wraps_secondary_cb;
    bool dst_is_texture;
    bool dst_supports_vk_input_attachment;
    int32_t dst_num_samples;
    bool dst_has_ycbcr;
    uint32_t dst_format;
    bool dst_can_be_blit_dst;
    bool src_is_rt;
    bool src_wraps_secondary_cb;
    bool src_is_texture;
    bool src_supports_vk_input_attachment;
    int32_t src_num_samples;
    bool src_has_ycbcr;
    uint32_t src_format;
    bool src_can_be_blit_src;
    bool copy_scales;
    bool prefer_discardable_msaa_attachment;
};

struct FfiSupportedTransferColorType {
    uint32_t color_type;
    size_t offset_alignment;
};

struct FfiProgramDescRenderPassPlan {
    uint32_t self_dep_flags;
    bool needs_resolve;
    uint32_t load_from_resolve;
};

struct FfiTestingCombination {
    uint32_t color_type;
    uint32_t vk_format;
};

static skgpu::Swizzle swizzle_from_key(uint16_t key) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto ch = [](uint16_t idx) -> char { return idx < 6 ? kChars[idx] : 'r'; };
    return skgpu::Swizzle(ch(key & 0xfu),
                          ch((key >> 4) & 0xfu),
                          ch((key >> 8) & 0xfu),
                          ch((key >> 12) & 0xfu));
}

}  // namespace

extern "C" {

// Util & TypesPriv
bool skia_rs_ganesh_vk_core_format_is_supported(uint32_t vk_format);
int8_t skia_rs_ganesh_vk_core_shader_stage_to_sksl_kind(uint32_t stage);
size_t skia_rs_ganesh_vk_core_spirv_word_count_to_byte_size(size_t word_count);
FfiVkSurfaceInfoFields skia_rs_ganesh_vk_core_image_spec_to_surface_info(
        FfiVkImageSpecFields spec, uint32_t sample_count, uint32_t level_count, bool is_protected);

// BackendSurface
uint32_t skia_rs_ganesh_vk_core_format_to_compression_type(uint32_t vk_format);
uint32_t skia_rs_ganesh_vk_core_ycbcr_backend_format_texture_type(
        bool ycbcr_is_valid, bool ycbcr_has_external_format, bool will_use_drm_format_modifiers);
uint32_t skia_rs_ganesh_vk_core_image_info_to_texture_type(
        bool ycbcr_is_valid, bool ycbcr_has_external_format, uint32_t image_tiling);
uint32_t skia_rs_ganesh_vk_core_apply_default_tex_rt_usage_flags(uint32_t flags);
uint32_t skia_rs_ganesh_vk_core_apply_default_rt_usage_flags(uint32_t flags);
FfiMakeTexture2DResult skia_rs_ganesh_vk_core_backend_format_make_texture_2d(
        uint32_t vk_format, bool ycbcr_is_valid);
uint32_t skia_rs_ganesh_vk_core_backend_rt_sample_count(uint32_t sample_count);
bool skia_rs_ganesh_vk_core_image_tiling_uses_drm_modifier(uint32_t image_tiling);

// Caps
size_t skia_rs_ganesh_vk_core_get_vk_formats(uint32_t* out_formats, size_t cap);
int32_t skia_rs_ganesh_vk_core_vk_format_table_index(uint32_t vk_format);
uint32_t skia_rs_ganesh_vk_core_get_intel_gpu_type(uint32_t device_id);
void skia_rs_ganesh_vk_core_scan_memory_type_lazy_support(const uint32_t* property_flags,
                                                          size_t count,
                                                          bool* out_has_lazy,
                                                          bool* out_has_lazy_protected);
void skia_rs_ganesh_vk_core_resolve_vk_caps(const FfiVkCapsInitInput* input,
                                            FfiVkCapsResolved* out);
uint16_t skia_rs_ganesh_vk_core_init_format_flags(uint32_t vk_flags);
FfiSampleCountsResult skia_rs_ganesh_vk_core_filter_sample_counts(
        uint32_t vk_sample_count_flags,
        uint32_t vendor_id,
        uint32_t device_id,
        bool allow_msaa_on_imagination,
        bool allow_msaa_on_new_intel);
bool skia_rs_ganesh_vk_core_stencil_format_features_supported(uint32_t optimal_tiling_features);
uint32_t skia_rs_ganesh_vk_core_select_preferred_stencil_format(bool s8_supported,
                                                                bool d24s8_supported);
bool skia_rs_ganesh_vk_core_format_is_srgb(uint32_t vk_format);
bool skia_rs_ganesh_vk_core_format_should_init(uint32_t vk_format,
                                               bool supports_ycbcr,
                                               bool supports_rgba10x6);
size_t skia_rs_ganesh_vk_core_format_color_type_infos(uint32_t vk_format,
                                                      FfiVkColorTypeInfoSpec* out_infos,
                                                      size_t cap);
size_t skia_rs_ganesh_vk_core_build_color_type_to_format_table(const bool* format_is_texturable,
                                                               size_t count,
                                                               uint32_t* out_table,
                                                               size_t out_cap);
bool skia_rs_ganesh_vk_core_can_copy_image(uint32_t dst_format,
                                           int32_t dst_sample_cnt,
                                           bool dst_has_ycbcr,
                                           uint32_t src_format,
                                           int32_t src_sample_cnt,
                                           bool src_has_ycbcr);
bool skia_rs_ganesh_vk_core_can_copy_as_blit(bool dst_can_be_blit_dst,
                                             bool src_can_be_blit_src,
                                             int32_t dst_sample_cnt,
                                             bool dst_has_ycbcr,
                                             int32_t src_sample_cnt,
                                             bool src_has_ycbcr);
bool skia_rs_ganesh_vk_core_can_copy_as_resolve(uint32_t dst_format,
                                                int32_t dst_sample_cnt,
                                                bool dst_has_ycbcr,
                                                uint32_t src_format,
                                                int32_t src_sample_cnt,
                                                bool src_has_ycbcr);
bool skia_rs_ganesh_vk_core_can_copy_surface(const FfiCanCopySurfaceInput* input);
int32_t skia_rs_ganesh_vk_core_resolve_rt_sample_count(int32_t requested_count,
                                                       const int32_t* counts,
                                                       size_t len);
int32_t skia_rs_ganesh_vk_core_max_rt_sample_count(const int32_t* counts, size_t len);
FfiSupportedTransferColorType skia_rs_ganesh_vk_core_supported_write_pixels_color_type(
        uint32_t surface_color_type,
        uint32_t vk_format,
        bool is_external,
        bool format_is_texturable);
FfiSupportedTransferColorType skia_rs_ganesh_vk_core_supported_read_pixels_color_type(
        uint32_t src_color_type,
        uint32_t vk_format,
        uint32_t compression,
        bool format_is_texturable);
uint32_t skia_rs_ganesh_vk_core_surface_supports_read_pixels(bool is_protected,
                                                             bool is_texture,
                                                             bool has_texture_image,
                                                             bool tex_has_valid_ycbcr,
                                                             uint32_t tex_vk_format,
                                                             bool is_render_target,
                                                             int32_t rt_num_samples);
bool skia_rs_ganesh_vk_core_surface_supports_write_pixels(bool is_render_target,
                                                          int32_t rt_num_samples,
                                                          bool is_texture,
                                                          bool has_texture_image,
                                                          bool tex_has_valid_ycbcr);
bool skia_rs_ganesh_vk_core_are_color_type_and_format_compatible(uint32_t color_type,
                                                                 uint32_t vk_format,
                                                                 bool ycbcr_is_valid,
                                                                 bool ycbcr_has_external_format,
                                                                 bool format_is_texturable);
uint32_t skia_rs_ganesh_vk_core_compression_type_to_vk_format(uint32_t compression,
                                                              bool etc2_texturable,
                                                              bool bc1_rgb_texturable,
                                                              bool bc1_rgba_texturable);
uint32_t skia_rs_ganesh_vk_core_dst_sample_flags_for_proxy(int32_t num_samples,
                                                           bool is_texture_proxy,
                                                           bool supports_vk_input_attachment);
bool skia_rs_ganesh_vk_core_supports_dynamic_msaa(bool supports_discardable_msaa_for_dmsaa,
                                                  bool supports_vk_input_attachment,
                                                  int32_t num_samples);
bool skia_rs_ganesh_vk_core_rt_supports_discardable_msaa(bool has_resolve_attachment,
                                                         bool resolve_supports_input_attachment,
                                                         int32_t rt_num_samples,
                                                         bool prefer_discardable_msaa,
                                                         bool supports_discardable_msaa_for_dmsaa);
bool skia_rs_ganesh_vk_core_program_info_uses_discardable_msaa(
        bool target_has_vk_resolve_with_input,
        int32_t program_num_samples,
        int32_t target_num_samples,
        bool prefer_discardable_msaa,
        bool supports_discardable_msaa_for_dmsaa);
FfiProgramDescRenderPassPlan skia_rs_ganesh_vk_core_plan_program_desc_rp(
        uint32_t render_pass_barriers,
        bool target_has_vk_resolve_with_input,
        int32_t program_num_samples,
        int32_t target_num_samples,
        uint32_t color_load_op,
        uint32_t override_flags,
        bool prefer_discardable_msaa,
        bool supports_discardable_msaa_for_dmsaa);
int32_t skia_rs_ganesh_vk_core_fragment_uniform_binding();
int32_t skia_rs_ganesh_vk_core_fragment_uniform_set();
uint32_t skia_rs_ganesh_vk_core_push_constant_stage_flags();
size_t skia_rs_ganesh_vk_core_testing_combinations(FfiTestingCombination* out, size_t cap);

}  // extern "C"

// ============================================================================
// 1. GrVkBackendSemaphore.cpp
// ============================================================================

class GrVkBackendSemaphoreData final : public GrBackendSemaphoreData {
public:
    GrVkBackendSemaphoreData(VkSemaphore semaphore) : fSemaphore(semaphore) {}

    VkSemaphore semaphore() const { return fSemaphore; }

private:
    void copyTo(AnySemaphoreData& data) const override {
        data.emplace<GrVkBackendSemaphoreData>(fSemaphore);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kVulkan; }
#endif

    VkSemaphore fSemaphore;
};

static const GrVkBackendSemaphoreData* get_and_cast_data(const GrBackendSemaphore& sem) {
    auto data = GrBackendSemaphorePriv::GetBackendData(sem);
    SkASSERT(!data || data->type() == GrBackendApi::kVulkan);
    return static_cast<const GrVkBackendSemaphoreData*>(data);
}

namespace GrBackendSemaphores {
GrBackendSemaphore MakeVk(VkSemaphore semaphore) {
    GrVkBackendSemaphoreData data(semaphore);
    return GrBackendSemaphorePriv::MakeGrBackendSemaphore(GrBackendApi::kVulkan, data);
}

VkSemaphore GetVkSemaphore(const GrBackendSemaphore& sem) {
    SkASSERT(sem.backend() == GrBackendApi::kVulkan);
    const GrVkBackendSemaphoreData* data = get_and_cast_data(sem);
    SkASSERT(data);
    return data->semaphore();
}
}  // namespace GrBackendSemaphores

// ============================================================================
// 2. GrVkTypesPriv.cpp
// ============================================================================

GrVkImageInfo GrVkImageInfoWithMutableState(const GrVkImageInfo& info,
                                            const skgpu::MutableTextureState* mutableState) {
    SkASSERT(mutableState);
    GrVkImageInfo newInfo = info;
    newInfo.fImageLayout = skgpu::MutableTextureStates::GetVkImageLayout(mutableState);
    newInfo.fCurrentQueueFamily = skgpu::MutableTextureStates::GetVkQueueFamilyIndex(mutableState);
    return newInfo;
}

GrVkSurfaceInfo GrVkImageSpecToSurfaceInfo(const GrVkImageSpec& vkSpec,
                                           uint32_t sampleCount,
                                           uint32_t levelCount,
                                           skgpu::Protected isProtected) {
    FfiVkImageSpecFields specFields{
            static_cast<uint32_t>(vkSpec.fImageTiling),
            static_cast<uint32_t>(vkSpec.fFormat),
            static_cast<uint32_t>(vkSpec.fImageUsageFlags),
            static_cast<uint32_t>(vkSpec.fSharingMode),
    };
    FfiVkSurfaceInfoFields out = skia_rs_ganesh_vk_core_image_spec_to_surface_info(
            specFields, sampleCount, levelCount, isProtected == skgpu::Protected::kYes);

    GrVkSurfaceInfo info;
    info.fSampleCount = out.sample_count;
    info.fLevelCount = out.level_count;
    info.fProtected = out.is_protected ? skgpu::Protected::kYes : skgpu::Protected::kNo;
    info.fImageTiling = static_cast<VkImageTiling>(out.image_tiling);
    info.fFormat = static_cast<VkFormat>(out.format);
    info.fImageUsageFlags = static_cast<VkImageUsageFlags>(out.image_usage_flags);
    info.fYcbcrConversionInfo = vkSpec.fYcbcrConversionInfo;
    info.fSharingMode = static_cast<VkSharingMode>(out.sharing_mode);
    return info;
}

// ============================================================================
// 3. GrVkUtil.cpp
// ============================================================================

bool GrVkFormatIsSupported(VkFormat format) {
    return skia_rs_ganesh_vk_core_format_is_supported(static_cast<uint32_t>(format));
}

SkSL::ProgramKind vk_shader_stage_to_skiasl_kind(VkShaderStageFlagBits stage) {
    SkASSERT(VK_SHADER_STAGE_VERTEX_BIT == stage || VK_SHADER_STAGE_FRAGMENT_BIT == stage);
    return static_cast<SkSL::ProgramKind>(
            skia_rs_ganesh_vk_core_shader_stage_to_sksl_kind(static_cast<uint32_t>(stage)));
}

bool GrCompileVkShaderModule(GrVkGpu* gpu,
                             const std::string& shaderString,
                             VkShaderStageFlagBits stage,
                             VkShaderModule* shaderModule,
                             VkPipelineShaderStageCreateInfo* stageInfo,
                             const SkSL::ProgramSettings& settings,
                             SkSL::NativeShader* outSPIRV,
                             SkSL::Program::Interface* outInterface) {
    TRACE_EVENT0("skia.shaders", "CompileVkShaderModule");
    skgpu::ShaderErrorHandler* errorHandler = gpu->getContext()->priv().getShaderErrorHandler();
    if (!skgpu::SkSLToSPIRV(gpu->vkCaps().shaderCaps(),
                            shaderString,
                            vk_shader_stage_to_skiasl_kind(stage),
                            settings,
                            outSPIRV,
                            outInterface,
                            errorHandler)) {
        return false;
    }
    return GrInstallVkShaderModule(gpu, *outSPIRV, stage, shaderModule, stageInfo);
}

bool GrInstallVkShaderModule(GrVkGpu* gpu,
                             const SkSL::NativeShader& spirv,
                             VkShaderStageFlagBits stage,
                             VkShaderModule* shaderModule,
                             VkPipelineShaderStageCreateInfo* stageInfo) {
    TRACE_EVENT0("skia.shaders", "InstallVkShaderModule");
    VkShaderModuleCreateInfo moduleCreateInfo;
    memset(&moduleCreateInfo, 0, sizeof(VkShaderModuleCreateInfo));
    moduleCreateInfo.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    moduleCreateInfo.pNext = nullptr;
    moduleCreateInfo.flags = 0;
    moduleCreateInfo.codeSize =
            skia_rs_ganesh_vk_core_spirv_word_count_to_byte_size(spirv.fBinary.size());
    moduleCreateInfo.pCode = spirv.fBinary.data();

    VkResult err;
    GR_VK_CALL_RESULT(
            gpu, err, CreateShaderModule(gpu->device(), &moduleCreateInfo, nullptr, shaderModule));
    if (err) {
        return false;
    }

    memset(stageInfo, 0, sizeof(VkPipelineShaderStageCreateInfo));
    stageInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stageInfo->pNext = nullptr;
    stageInfo->flags = 0;
    stageInfo->stage = stage;
    stageInfo->module = *shaderModule;
    stageInfo->pName = "main";
    stageInfo->pSpecializationInfo = nullptr;
    return true;
}

// ============================================================================
// 4. GrVkBackendSurface.cpp
// ============================================================================

class GrVkBackendFormatData final : public GrBackendFormatData {
public:
    GrVkBackendFormatData(VkFormat format, const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo)
            : fFormat(format), fYcbcrConversionInfo(ycbcrInfo) {}

    VkFormat asVkFormat() const { return fFormat; }
    const skgpu::VulkanYcbcrConversionInfo* getYcbcrConversionInfo() const {
        return &fYcbcrConversionInfo;
    }

private:
    SkTextureCompressionType compressionType() const override {
        return static_cast<SkTextureCompressionType>(
                skia_rs_ganesh_vk_core_format_to_compression_type(static_cast<uint32_t>(fFormat)));
    }

    size_t bytesPerBlock() const override { return skgpu::VkFormatBytesPerBlock(fFormat); }
    int stencilBits() const override { return skgpu::VkFormatStencilBits(fFormat); }
    uint32_t channelMask() const override { return skgpu::VkFormatChannels(fFormat); }
    GrColorFormatDesc desc() const override { return GrVkFormatDesc(fFormat); }

    bool equal(const GrBackendFormatData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kVulkan);
        if (auto otherVk = static_cast<const GrVkBackendFormatData*>(that)) {
            return fFormat == otherVk->fFormat &&
                   fYcbcrConversionInfo == otherVk->fYcbcrConversionInfo;
        }
        return false;
    }

    std::string toString() const override {
#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
        return skgpu::VkFormatToStr(fFormat);
#else
        return "";
#endif
    }

    void copyTo(AnyFormatData& formatData) const override {
        formatData.emplace<GrVkBackendFormatData>(fFormat, fYcbcrConversionInfo);
    }

    void makeTexture2D() override {
        FfiMakeTexture2DResult res = skia_rs_ganesh_vk_core_backend_format_make_texture_2d(
                static_cast<uint32_t>(fFormat), fYcbcrConversionInfo.isValid());
        if (res.clear_ycbcr) {
            fYcbcrConversionInfo = skgpu::VulkanYcbcrConversionInfo();
        }
        fFormat = static_cast<VkFormat>(res.vk_format);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kVulkan; }
#endif

    VkFormat fFormat;
    skgpu::VulkanYcbcrConversionInfo fYcbcrConversionInfo;
};

static const GrVkBackendFormatData* get_and_cast_data(const GrBackendFormat& format) {
    auto data = GrBackendSurfacePriv::GetBackendData(format);
    SkASSERT(!data || data->type() == GrBackendApi::kVulkan);
    return static_cast<const GrVkBackendFormatData*>(data);
}

namespace GrBackendFormats {

GrBackendFormat MakeVk(VkFormat format, bool willUseDRMFormatModifiers) {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::k2D,
            GrBackendApi::kVulkan,
            GrVkBackendFormatData(format, skgpu::VulkanYcbcrConversionInfo{}));
}

GrBackendFormat MakeVk(const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo,
                       bool willUseDRMFormatModifiers) {
    SkASSERT(ycbcrInfo.isValid());
    GrTextureType textureType = static_cast<GrTextureType>(
            skia_rs_ganesh_vk_core_ycbcr_backend_format_texture_type(
                    ycbcrInfo.isValid(), ycbcrInfo.hasExternalFormat(), willUseDRMFormatModifiers));
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            textureType,
            GrBackendApi::kVulkan,
            GrVkBackendFormatData(ycbcrInfo.format(), ycbcrInfo));
}

bool AsVkFormat(const GrBackendFormat& format, VkFormat* vkFormat) {
    SkASSERT(vkFormat);
    if (format.isValid() && format.backend() == GrBackendApi::kVulkan) {
        const GrVkBackendFormatData* data = get_and_cast_data(format);
        SkASSERT(data);
        *vkFormat = data->asVkFormat();
        return true;
    }
    return false;
}

const skgpu::VulkanYcbcrConversionInfo* GetVkYcbcrConversionInfo(const GrBackendFormat& format) {
    if (format.isValid() && format.backend() == GrBackendApi::kVulkan) {
        const GrVkBackendFormatData* data = get_and_cast_data(format);
        SkASSERT(data);
        return data->getYcbcrConversionInfo();
    }
    return nullptr;
}

}  // namespace GrBackendFormats

class GrVkBackendTextureData final : public GrBackendTextureData {
public:
    GrVkBackendTextureData(const GrVkImageInfo& info,
                           sk_sp<skgpu::MutableTextureState> mutableState = nullptr)
            : fVkInfo(info) {
        if (mutableState) {
            fMutableState = std::move(mutableState);
        } else {
            fMutableState =
                    sk_make_sp<skgpu::MutableTextureState>(skgpu::MutableTextureStates::MakeVulkan(
                            info.fImageLayout, info.fCurrentQueueFamily));
        }
    }

    const GrVkImageInfo& info() const { return fVkInfo; }

    sk_sp<skgpu::MutableTextureState> getMutableState() const override { return fMutableState; }
    void setMutableState(const skgpu::MutableTextureState& state) override {
        fMutableState->set(state);
    }

    skgpu::MutableTextureState* mutableState() { return fMutableState.get(); }
    const skgpu::MutableTextureState* mutableState() const { return fMutableState.get(); }

private:
    void copyTo(AnyTextureData& textureData) const override {
        textureData.emplace<GrVkBackendTextureData>(fVkInfo, fMutableState);
    }

    bool isProtected() const override { return fVkInfo.fProtected == skgpu::Protected::kYes; }

#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendTextureData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kVulkan);
        if (auto otherVk = static_cast<const GrVkBackendTextureData*>(that)) {
            if (fMutableState != otherVk->fMutableState) {
                return false;
            }
            return GrVkImageInfoWithMutableState(fVkInfo, fMutableState.get()) ==
                   GrVkImageInfoWithMutableState(otherVk->fVkInfo, fMutableState.get());
        }
        return false;
    }
#endif

    bool isSameTexture(const GrBackendTextureData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kVulkan);
        if (auto otherVk = static_cast<const GrVkBackendTextureData*>(that)) {
            return fVkInfo.fImage == otherVk->fVkInfo.fImage;
        }
        return false;
    }

    GrBackendFormat getBackendFormat() const override {
        auto info = GrVkImageInfoWithMutableState(fVkInfo, fMutableState.get());
        bool usesDRMModifier = skia_rs_ganesh_vk_core_image_tiling_uses_drm_modifier(
                static_cast<uint32_t>(info.fImageTiling));
        if (info.fYcbcrConversionInfo.isValid()) {
            SkASSERT(info.fFormat == info.fYcbcrConversionInfo.format());
            return GrBackendFormats::MakeVk(info.fYcbcrConversionInfo, usesDRMModifier);
        }
        return GrBackendFormats::MakeVk(info.fFormat, usesDRMModifier);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kVulkan; }
#endif

    GrVkImageInfo fVkInfo;
    sk_sp<skgpu::MutableTextureState> fMutableState;
};

static const GrVkBackendTextureData* get_and_cast_data(const GrBackendTexture& texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kVulkan);
    return static_cast<const GrVkBackendTextureData*>(data);
}

static GrVkBackendTextureData* get_and_cast_data(GrBackendTexture* texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kVulkan);
    return static_cast<GrVkBackendTextureData*>(data);
}

static GrTextureType vk_image_info_to_texture_type(const GrVkImageInfo& info) {
    return static_cast<GrTextureType>(skia_rs_ganesh_vk_core_image_info_to_texture_type(
            info.fYcbcrConversionInfo.isValid(),
            info.fYcbcrConversionInfo.hasExternalFormat(),
            static_cast<uint32_t>(info.fImageTiling)));
}

namespace GrBackendTextures {

GrBackendTexture MakeVk(int width,
                        int height,
                        const GrVkImageInfo& vkInfo,
                        std::string_view label) {
    GrVkImageInfo resolved = vkInfo;
    resolved.fImageUsageFlags = skia_rs_ganesh_vk_core_apply_default_tex_rt_usage_flags(
            static_cast<uint32_t>(vkInfo.fImageUsageFlags));
    return GrBackendSurfacePriv::MakeGrBackendTexture(
            width,
            height,
            label,
            skgpu::Mipmapped(vkInfo.fLevelCount > 1),
            GrBackendApi::kVulkan,
            vk_image_info_to_texture_type(vkInfo),
            GrVkBackendTextureData(resolved));
}

GrBackendTexture MakeVk(int width,
                        int height,
                        const GrVkImageInfo& vkInfo,
                        sk_sp<skgpu::MutableTextureState> mutableState) {
    GrVkImageInfo resolved = vkInfo;
    resolved.fImageUsageFlags = skia_rs_ganesh_vk_core_apply_default_tex_rt_usage_flags(
            static_cast<uint32_t>(vkInfo.fImageUsageFlags));
    return GrBackendSurfacePriv::MakeGrBackendTexture(
            width,
            height,
            /*label=*/{},
            skgpu::Mipmapped(vkInfo.fLevelCount > 1),
            GrBackendApi::kVulkan,
            vk_image_info_to_texture_type(vkInfo),
            GrVkBackendTextureData(resolved, std::move(mutableState)));
}

bool GetVkImageInfo(const GrBackendTexture& tex, GrVkImageInfo* outInfo) {
    if (!tex.isValid() || tex.backend() != GrBackendApi::kVulkan) {
        return false;
    }
    const GrVkBackendTextureData* data = get_and_cast_data(tex);
    SkASSERT(data);
    *outInfo = GrVkImageInfoWithMutableState(data->info(), data->mutableState());
    return true;
}

void SetVkImageLayout(GrBackendTexture* tex, VkImageLayout layout) {
    if (tex && tex->isValid() && tex->backend() == GrBackendApi::kVulkan) {
        GrVkBackendTextureData* data = get_and_cast_data(tex);
        SkASSERT(data);
        skgpu::MutableTextureStates::SetVkImageLayout(data->mutableState(), layout);
    }
}

}  // namespace GrBackendTextures

class GrVkBackendRenderTargetData final : public GrBackendRenderTargetData {
public:
    GrVkBackendRenderTargetData(const GrVkImageInfo& info,
                                sk_sp<skgpu::MutableTextureState> mutableState = nullptr)
            : fVkInfo(info) {
        if (mutableState) {
            fMutableState = std::move(mutableState);
        } else {
            fMutableState =
                    sk_make_sp<skgpu::MutableTextureState>(skgpu::MutableTextureStates::MakeVulkan(
                            info.fImageLayout, info.fCurrentQueueFamily));
        }
    }

    const GrVkImageInfo& info() const { return fVkInfo; }

    sk_sp<skgpu::MutableTextureState> getMutableState() const override { return fMutableState; }
    void setMutableState(const skgpu::MutableTextureState& state) override {
        fMutableState->set(state);
    }

    skgpu::MutableTextureState* mutableState() { return fMutableState.get(); }
    const skgpu::MutableTextureState* mutableState() const { return fMutableState.get(); }

private:
    GrBackendFormat getBackendFormat() const override {
        auto info = GrVkImageInfoWithMutableState(fVkInfo, fMutableState.get());
        if (info.fYcbcrConversionInfo.isValid()) {
            SkASSERT(info.fFormat == info.fYcbcrConversionInfo.format());
            return GrBackendFormats::MakeVk(info.fYcbcrConversionInfo);
        }
        return GrBackendFormats::MakeVk(info.fFormat);
    }

    bool isProtected() const override { return fVkInfo.fProtected == skgpu::Protected::kYes; }

#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendRenderTargetData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kVulkan);
        if (auto otherVk = static_cast<const GrVkBackendRenderTargetData*>(that)) {
            if (fMutableState != otherVk->fMutableState) {
                return false;
            }
            return GrVkImageInfoWithMutableState(fVkInfo, fMutableState.get()) ==
                   GrVkImageInfoWithMutableState(otherVk->fVkInfo, fMutableState.get());
        }
        return false;
    }
#endif

    void copyTo(AnyRenderTargetData& rtData) const override {
        rtData.emplace<GrVkBackendRenderTargetData>(fVkInfo, fMutableState);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kVulkan; }
#endif

    GrVkImageInfo fVkInfo;
    sk_sp<skgpu::MutableTextureState> fMutableState;
};

static const GrVkBackendRenderTargetData* get_and_cast_data(const GrBackendRenderTarget& rt) {
    auto data = GrBackendSurfacePriv::GetBackendData(rt);
    SkASSERT(!data || data->type() == GrBackendApi::kVulkan);
    return static_cast<const GrVkBackendRenderTargetData*>(data);
}

static GrVkBackendRenderTargetData* get_and_cast_data(GrBackendRenderTarget* rt) {
    auto data = GrBackendSurfacePriv::GetBackendData(rt);
    SkASSERT(!data || data->type() == GrBackendApi::kVulkan);
    return static_cast<GrVkBackendRenderTargetData*>(data);
}

namespace GrBackendRenderTargets {

GrBackendRenderTarget MakeVk(int width, int height, const GrVkImageInfo& vkInfo) {
    GrVkImageInfo resolved = vkInfo;
    resolved.fImageUsageFlags = skia_rs_ganesh_vk_core_apply_default_rt_usage_flags(
            static_cast<uint32_t>(vkInfo.fImageUsageFlags));
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            width,
            height,
            skia_rs_ganesh_vk_core_backend_rt_sample_count(vkInfo.fSampleCount),
            /*stencilBits=*/0,
            GrBackendApi::kVulkan,
            /*framebufferOnly=*/false,
            GrVkBackendRenderTargetData(resolved));
}

GrBackendRenderTarget MakeVk(int width,
                             int height,
                             const GrVkImageInfo& vkInfo,
                             sk_sp<skgpu::MutableTextureState> mutableState) {
    GrVkImageInfo resolved = vkInfo;
    resolved.fImageUsageFlags = skia_rs_ganesh_vk_core_apply_default_rt_usage_flags(
            static_cast<uint32_t>(vkInfo.fImageUsageFlags));
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            width,
            height,
            skia_rs_ganesh_vk_core_backend_rt_sample_count(vkInfo.fSampleCount),
            /*stencilBits=*/0,
            GrBackendApi::kVulkan,
            /*framebufferOnly=*/false,
            GrVkBackendRenderTargetData(resolved, std::move(mutableState)));
}

bool GetVkImageInfo(const GrBackendRenderTarget& rt, GrVkImageInfo* outInfo) {
    if (!rt.isValid() || rt.backend() != GrBackendApi::kVulkan) {
        return false;
    }
    const GrVkBackendRenderTargetData* data = get_and_cast_data(rt);
    SkASSERT(data);
    *outInfo = GrVkImageInfoWithMutableState(data->info(), data->mutableState());
    return true;
}

void SetVkImageLayout(GrBackendRenderTarget* rt, VkImageLayout layout) {
    if (rt && rt->isValid() && rt->backend() == GrBackendApi::kVulkan) {
        GrVkBackendRenderTargetData* data = get_and_cast_data(rt);
        skgpu::MutableTextureStates::SetVkImageLayout(data->mutableState(), layout);
    }
}

}  // namespace GrBackendRenderTargets

// ============================================================================
// 5. GrVkCaps.cpp
// ============================================================================

GrVkCaps::GrVkCaps(const GrContextOptions& contextOptions,
                   const skgpu::VulkanInterface* vkInterface,
                   VkPhysicalDevice physDev,
                   const VkPhysicalDeviceFeatures2& features,
                   uint32_t instanceVersion,
                   uint32_t physicalDeviceVersion,
                   const skgpu::VulkanExtensions& extensions,
                   GrProtected isProtected)
        : INHERITED(contextOptions) {
    fShaderCaps = std::make_unique<GrShaderCaps>();
    this->init(contextOptions,
               vkInterface,
               physDev,
               features,
               physicalDeviceVersion,
               extensions,
               isProtected);
}

bool GrVkCaps::canCopyImage(VkFormat dstFormat,
                            int dstSampleCnt,
                            bool dstHasYcbcr,
                            VkFormat srcFormat,
                            int srcSampleCnt,
                            bool srcHasYcbcr) const {
    return skia_rs_ganesh_vk_core_can_copy_image(static_cast<uint32_t>(dstFormat),
                                                 dstSampleCnt,
                                                 dstHasYcbcr,
                                                 static_cast<uint32_t>(srcFormat),
                                                 srcSampleCnt,
                                                 srcHasYcbcr);
}

bool GrVkCaps::canCopyAsBlit(VkFormat dstFormat,
                             int dstSampleCnt,
                             bool dstIsLinear,
                             bool dstHasYcbcr,
                             VkFormat srcFormat,
                             int srcSampleCnt,
                             bool srcIsLinear,
                             bool srcHasYcbcr) const {
    return skia_rs_ganesh_vk_core_can_copy_as_blit(
            this->formatCanBeDstofBlit(dstFormat, dstIsLinear),
            this->formatCanBeSrcofBlit(srcFormat, srcIsLinear),
            dstSampleCnt,
            dstHasYcbcr,
            srcSampleCnt,
            srcHasYcbcr);
}

bool GrVkCaps::canCopyAsResolve(VkFormat dstFormat,
                                int dstSampleCnt,
                                bool dstHasYcbcr,
                                VkFormat srcFormat,
                                int srcSampleCnt,
                                bool srcHasYcbcr) const {
    return skia_rs_ganesh_vk_core_can_copy_as_resolve(static_cast<uint32_t>(dstFormat),
                                                      dstSampleCnt,
                                                      dstHasYcbcr,
                                                      static_cast<uint32_t>(srcFormat),
                                                      srcSampleCnt,
                                                      srcHasYcbcr);
}

bool GrVkCaps::onCanCopySurface(const GrSurfaceProxy* dst,
                                const SkIRect& dstRect,
                                const GrSurfaceProxy* src,
                                const SkIRect& srcRect) const {
    FfiCanCopySurfaceInput inp{};
    inp.dst_is_protected = (dst->isProtected() == GrProtected::kYes);
    inp.src_is_protected = (src->isProtected() == GrProtected::kYes);
    if (const GrRenderTargetProxy* rtProxy = dst->asRenderTargetProxy()) {
        inp.dst_is_rt = true;
        inp.dst_wraps_secondary_cb = rtProxy->wrapsVkSecondaryCB();
        inp.dst_is_texture = SkToBool(dst->asTextureProxy());
        inp.dst_supports_vk_input_attachment = rtProxy->supportsVkInputAttachment();
        inp.dst_num_samples = rtProxy->numSamples();
    }
    if (const GrRenderTargetProxy* rtProxy = src->asRenderTargetProxy()) {
        inp.src_is_rt = true;
        inp.src_wraps_secondary_cb = rtProxy->wrapsVkSecondaryCB();
        inp.src_is_texture = SkToBool(src->asTextureProxy());
        inp.src_supports_vk_input_attachment = rtProxy->supportsVkInputAttachment();
        inp.src_num_samples = rtProxy->numSamples();
    }

    if (auto ycbcr = GrBackendFormats::GetVkYcbcrConversionInfo(dst->backendFormat())) {
        inp.dst_has_ycbcr = ycbcr->isValid();
    }
    if (auto ycbcr = GrBackendFormats::GetVkYcbcrConversionInfo(src->backendFormat())) {
        inp.src_has_ycbcr = ycbcr->isValid();
    }

    VkFormat dstFormat = VK_FORMAT_UNDEFINED;
    VkFormat srcFormat = VK_FORMAT_UNDEFINED;
    SkAssertResult(GrBackendFormats::AsVkFormat(dst->backendFormat(), &dstFormat));
    SkAssertResult(GrBackendFormats::AsVkFormat(src->backendFormat(), &srcFormat));
    inp.dst_format = static_cast<uint32_t>(dstFormat);
    inp.src_format = static_cast<uint32_t>(srcFormat);
    inp.dst_can_be_blit_dst = this->formatCanBeDstofBlit(dstFormat, /*linearTiled=*/false);
    inp.src_can_be_blit_src = this->formatCanBeSrcofBlit(srcFormat, /*linearTiled=*/false);
    inp.copy_scales = (srcRect.size() != dstRect.size());
    inp.prefer_discardable_msaa_attachment = this->preferDiscardableMSAAAttachment();

    return skia_rs_ganesh_vk_core_can_copy_surface(&inp);
}

void GrVkCaps::init(const GrContextOptions& contextOptions,
                    const skgpu::VulkanInterface* vkInterface,
                    VkPhysicalDevice physDev,
                    const VkPhysicalDeviceFeatures2& features,
                    uint32_t physicalDeviceVersion,
                    const skgpu::VulkanExtensions& extensions,
                    GrProtected isProtected) {
    VkPhysicalDeviceProperties properties;
    GR_VK_CALL(vkInterface, GetPhysicalDeviceProperties(physDev, &properties));

#if defined(GPU_TEST_UTILS)
    this->setDeviceName(properties.deviceName);
#endif

    VkPhysicalDeviceMemoryProperties memoryProperties;
    GR_VK_CALL(vkInterface, GetPhysicalDeviceMemoryProperties(physDev, &memoryProperties));

    SkASSERT(physicalDeviceVersion <= properties.apiVersion);

    // Push default YCbCr conversion info so index 0 represents "no conversion".
    fYcbcrInfos.push_back(skgpu::VulkanYcbcrConversionInfo());

    FfiVkCapsInitInput inp{};
    inp.vendor_id = properties.vendorID;
    inp.device_id = properties.deviceID;
    inp.driver_version = properties.driverVersion;
    inp.max_vertex_input_attributes = properties.limits.maxVertexInputAttributes;
    inp.standard_sample_locations = SkToBool(properties.limits.standardSampleLocations);
    inp.max_image_dimension_2d = properties.limits.maxImageDimension2D;
    inp.max_push_constants_size = properties.limits.maxPushConstantsSize;
    inp.optimal_buffer_copy_row_pitch_alignment =
            properties.limits.optimalBufferCopyRowPitchAlignment;
    inp.max_descriptor_set_input_attachments =
            properties.limits.maxDescriptorSetInputAttachments;
    inp.max_sampler_anisotropy = properties.limits.maxSamplerAnisotropy;
    inp.max_draw_indirect_count = properties.limits.maxDrawIndirectCount;
    inp.max_per_stage_descriptor_sampled_images =
            properties.limits.maxPerStageDescriptorSampledImages;
    inp.max_per_stage_descriptor_samplers = properties.limits.maxPerStageDescriptorSamplers;

    inp.feature_dual_src_blend = SkToBool(features.features.dualSrcBlend);
    inp.feature_draw_indirect_first_instance =
            SkToBool(features.features.drawIndirectFirstInstance);
    inp.feature_multi_draw_indirect = SkToBool(features.features.multiDrawIndirect);
    inp.has_swapchain_ext = extensions.hasExtension(VK_KHR_SWAPCHAIN_EXTENSION_NAME, 1);
#ifdef SK_BUILD_FOR_ANDROID
    inp.has_android_ahb_ext = extensions.hasExtension(
            VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME, 2);
#endif

    const auto ycbcrFeatures =
            skgpu::GetExtensionFeatureStruct<VkPhysicalDeviceSamplerYcbcrConversionFeatures>(
                    features, VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES);
    const auto vk11Features = skgpu::GetExtensionFeatureStruct<VkPhysicalDeviceVulkan11Features>(
            features, VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES);
    inp.has_ycbcr_conversion_feature =
            (ycbcrFeatures && ycbcrFeatures->samplerYcbcrConversion) ||
            (vk11Features && vk11Features->samplerYcbcrConversion);

    inp.has_drm_format_modifier_ext =
            extensions.hasExtension(VK_EXT_IMAGE_DRM_FORMAT_MODIFIER_EXTENSION_NAME, 1);

    const auto deviceFaultFeatures =
            skgpu::GetExtensionFeatureStruct<VkPhysicalDeviceFaultFeaturesEXT>(
                    features, VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FAULT_FEATURES_EXT);
    inp.has_device_fault_feature = deviceFaultFeatures && deviceFaultFeatures->deviceFault;

    const auto frameBoundaryFeatures =
            skgpu::GetExtensionFeatureStruct<VkPhysicalDeviceFrameBoundaryFeaturesEXT>(
                    features, VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT);
    inp.has_frame_boundary_feature = frameBoundaryFeatures && frameBoundaryFeatures->frameBoundary;

    const auto cacheControlFeatures =
            skgpu::GetExtensionFeatureStruct<VkPhysicalDevicePipelineCreationCacheControlFeatures>(
                    features,
                    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES);
    const auto vk13Features = skgpu::GetExtensionFeatureStruct<VkPhysicalDeviceVulkan13Features>(
            features, VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES);
    inp.has_pipeline_cache_control_feature =
            (cacheControlFeatures && cacheControlFeatures->pipelineCreationCacheControl) ||
            (vk13Features && vk13Features->pipelineCreationCacheControl);

    inp.has_conservative_raster_ext =
            extensions.hasExtension(VK_EXT_CONSERVATIVE_RASTERIZATION_EXTENSION_NAME, 1);

    if (extensions.hasExtension(VK_EXT_BLEND_OPERATION_ADVANCED_EXTENSION_NAME, 2)) {
        inp.has_blend_op_advanced_ext = true;
        VkPhysicalDeviceBlendOperationAdvancedPropertiesEXT blendProps{};
        blendProps.sType =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_PROPERTIES_EXT;
        VkPhysicalDeviceProperties2 props{};
        props.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2;
        props.pNext = &blendProps;
        GR_VK_CALL(vkInterface, GetPhysicalDeviceProperties2(physDev, &props));
        inp.blend_op_advanced_all_operations = (blendProps.advancedBlendAllOperations == VK_TRUE);
        auto blendFeatures =
                skgpu::GetExtensionFeatureStruct<VkPhysicalDeviceBlendOperationAdvancedFeaturesEXT>(
                        features,
                        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT);
        inp.blend_op_advanced_coherent_operations =
                (blendFeatures && blendFeatures->advancedBlendCoherentOperations == VK_TRUE);
    }

    std::array<uint32_t, VK_MAX_MEMORY_TYPES> memFlags{};
    uint32_t memCount = std::min<uint32_t>(memoryProperties.memoryTypeCount, VK_MAX_MEMORY_TYPES);
    for (uint32_t i = 0; i < memCount; ++i) {
        memFlags[i] = memoryProperties.memoryTypes[i].propertyFlags;
    }
    skia_rs_ganesh_vk_core_scan_memory_type_lazy_support(
            memFlags.data(), memCount, &inp.has_lazy_memory, &inp.has_lazy_protected_memory);

    inp.is_protected = (isProtected == GrProtected::kYes);
    inp.allow_msaa_on_imagination = contextOptions.fAllowMSAAOnImagination;
    inp.allow_discardable_msaa_on_imagination = contextOptions.fAllowDiscardableMSAAOnImagination;
    inp.max_cached_vulkan_secondary_command_buffers =
            contextOptions.fMaxCachedVulkanSecondaryCommandBuffers;
    inp.disable_driver_correctness_workarounds =
            contextOptions.fDisableDriverCorrectnessWorkarounds;
#if defined(SK_BUILD_FOR_WIN)
    inp.is_win = true;
#endif
#if defined(SK_BUILD_FOR_ANDROID)
    inp.is_android = true;
    char androidAPIVersionStr[PROP_VALUE_MAX];
    int strLength = __system_property_get("ro.build.version.sdk", androidAPIVersionStr);
    inp.android_api_version = (strLength == 0) ? 0 : atoi(androidAPIVersionStr);
#endif
#if defined(SK_BUILD_FOR_UNIX)
    inp.is_unix = true;
#endif

    FfiVkCapsResolved r{};
    skia_rs_ganesh_vk_core_resolve_vk_caps(&inp, &r);

    // Apply resolved GrCaps fields
    fMipmapSupport = r.mipmap_support;
    fAnisoSupport = r.aniso_support;
    fNPOTTextureTileSupport = r.npot_texture_tile_support;
    fReuseScratchTextures = r.reuse_scratch_textures;
    fReuseScratchBuffers = r.reuse_scratch_buffers;
    fGpuTracingSupport = r.gpu_tracing_support;
    fOversizedStencilSupport = r.oversized_stencil_support;
    fDrawInstancedSupport = r.draw_instanced_support;
    fSemaphoreSupport = r.semaphore_support;
    fBackendSemaphoreSupport = r.backend_semaphore_support;
    fFinishedProcAsyncCallbackSupport = r.finished_proc_async_callback_support;
    fCrossContextTextureSupport = r.cross_context_texture_support;
    fHalfFloatVertexAttributeSupport = r.half_float_vertex_attribute_support;
    fReadPixelsRowBytesSupport = r.read_pixels_row_bytes_support;
    fWritePixelsRowBytesSupport = r.write_pixels_row_bytes_support;
    fTransferFromBufferToTextureSupport = r.transfer_from_buffer_to_texture_support;
    fTransferFromSurfaceToBufferSupport = r.transfer_from_surface_to_buffer_support;
    fTransferFromBufferToBufferSupport = r.transfer_from_buffer_to_buffer_support;
    fDynamicStateArrayGeometryProcessorTextureSupport = r.dynamic_state_array_gp_texture_support;
    fTextureBarrierSupport = r.texture_barrier_support;
    fSupportsAHardwareBufferImages = r.supports_ahardware_buffer_images;
    fSupportsProtectedContent = r.supports_protected_content;
    fPreferDiscardableMSAAAttachment = r.prefer_discardable_msaa_attachment;
    fPreferFullscreenClears = r.prefer_fullscreen_clears;
    fDiscardStencilValuesAfterRenderPass = r.discard_stencil_values_after_render_pass;
    fClearsAreFasterThanLoads = r.clears_are_faster_than_loads;
    fNativeDrawIndirectSupport = r.native_draw_indirect_support;
    fMaxVertexAttributes = r.max_vertex_attributes;
    fSampleLocationsSupport = r.sample_locations_support;
    fConservativeRasterSupport = r.conservative_raster_support;
    fWireframeSupport = r.wireframe_support;
    fMaxRenderTargetSize = r.max_render_target_size;
    fMaxTextureSize = r.max_texture_size;
    fMaxPreferredRenderTargetSize = r.max_preferred_render_target_size;
    fMaxPushConstantsSize = r.max_push_constants_size;
    fTransferBufferRowBytesAlignment = r.transfer_buffer_row_bytes_alignment;
    fBufferMapThreshold = r.buffer_map_threshold;
    fMapBufferFlags = r.map_buffer_flags;
    fBlendEquationSupport = static_cast<BlendEquationSupport>(r.blend_equation_support);
    fShouldCollapseSrcOverToSrcWhenAble = r.should_collapse_src_over_to_src_when_able;
    fEnforceImageFootprintFitsIn32Bits = r.enforce_image_footprint_fits_in_32_bits;
    fAvoidWritePixelsFastPath = r.avoid_write_pixels_fast_path;

    // Apply resolved GrShaderCaps fields
    GrShaderCaps* shaderCaps = fShaderCaps.get();
    shaderCaps->fVersionDeclString = "#version 330\n";
    shaderCaps->fMustDeclareFragmentFrontFacing = r.shader_must_declare_fragment_front_facing;
    shaderCaps->fFlatInterpolationSupport = r.shader_flat_interpolation_support;
    shaderCaps->fPreferFlatInterpolation = r.shader_prefer_flat_interpolation;
    shaderCaps->fSampleMaskSupport = r.shader_sample_mask_support;
    shaderCaps->fShaderDerivativeSupport = r.shader_derivative_support;
    shaderCaps->fExplicitTextureLodSupport = r.shader_explicit_texture_lod_support;
    shaderCaps->fDualSourceBlendingSupport = r.shader_dual_source_blending_support;
    shaderCaps->fIntegerSupport = r.shader_integer_support;
    shaderCaps->fNonsquareMatrixSupport = r.shader_nonsquare_matrix_support;
    shaderCaps->fInverseHyperbolicSupport = r.shader_inverse_hyperbolic_support;
    shaderCaps->fVertexIDSupport = r.shader_vertex_id_support;
    shaderCaps->fInfinitySupport = r.shader_infinity_support;
    shaderCaps->fNonconstantArrayIndexSupport = r.shader_nonconstant_array_index_support;
    shaderCaps->fBitManipulationSupport = r.shader_bit_manipulation_support;
    shaderCaps->fFloatIs32Bits = r.shader_float_is_32_bits;
    shaderCaps->fHalfIs32Bits = r.shader_half_is_32_bits;
    shaderCaps->fMaxFragmentSamplers = r.shader_max_fragment_samplers;
    shaderCaps->fAdvBlendEqInteraction =
            static_cast<GrShaderCaps::AdvBlendEqInteraction>(r.shader_adv_blend_eq_interaction);
    shaderCaps->fPerlinNoiseRoundingFix = r.shader_perlin_noise_rounding_fix;
    shaderCaps->fAtan2ImplementedAsAtanYOverX = r.shader_atan2_implemented_as_atan_y_over_x;
    shaderCaps->fRewriteMatrixVectorMultiply = r.shader_rewrite_matrix_vector_multiply;
    shaderCaps->fCannotUseRelaxedPrecisionOnImageSample =
            r.shader_cannot_use_relaxed_precision_on_image_sample;

    // Apply resolved GrVkCaps fields
    fMustSyncCommandBuffersWithQueue = r.must_sync_command_buffers_with_queue;
    fSleepAfterLostDeviceWait = r.sleep_after_lost_device_wait;
    fShouldAlwaysUseDedicatedImageMemory = r.should_always_use_dedicated_image_memory;
    fAvoidUpdateBuffers = r.avoid_update_buffers;
    fSupportsSwapchain = r.supports_swapchain;
    fSupportsAndroidHWBExternalMemory = r.supports_android_hwb_external_memory;
    fSupportsYcbcrConversion = r.supports_ycbcr_conversion;
    fSupportsDRMFormatModifiers = r.supports_drm_format_modifiers;
    fSupportsDeviceFaultInfo = r.supports_device_fault_info;
    fSupportsFrameBoundary = r.supports_frame_boundary;
    fSupportsPipelineCreationCacheControl = r.supports_pipeline_creation_cache_control;
    fPreferPrimaryOverSecondaryCommandBuffers = r.prefer_primary_over_secondary_command_buffers;
    fMustInvalidatePrimaryCmdBufferStateAfterClearAttachments =
            r.must_invalidate_primary_cmd_buffer_state_after_clear_attachments;
    fGpuOnlyBuffersMorePerformant = r.gpu_only_buffers_more_performant;
    fShouldPersistentlyMapCpuToGpuBuffers = r.should_persistently_map_cpu_to_gpu_buffers;
    fMaxPerPoolCachedSecondaryCommandBuffers = r.max_per_pool_cached_secondary_command_buffers;
    fMaxInputAttachmentDescriptors = r.max_input_attachment_descriptors;
    fMaxSamplerAnisotropy = r.max_sampler_anisotropy;
    fMustLoadFullImageWithDiscardableMSAA = r.must_load_full_image_with_discardable_msaa;
    fSupportsDiscardableMSAAForDMSAA = r.supports_discardable_msaa_for_dmsaa;
    fSupportsMemorylessAttachments = r.supports_memoryless_attachments;
    fMustLeakDescriptorPoolOnError = r.must_leak_descriptor_pool_on_error;
    fMaxDrawIndirectDrawCount = r.max_draw_indirect_draw_count;

    SkASSERT(!fNativeDrawIndirectSupport || fMaxDrawIndirectDrawCount == 1 ||
             features.features.multiDrawIndirect);

    this->initFormatTable(contextOptions, vkInterface, physDev, properties, features, extensions);
    this->initStencilFormat(vkInterface, physDev);
    this->finishInitialization(contextOptions);
}

void GrVkCaps::applyDriverCorrectnessWorkarounds(const GrContextOptions&,
                                                 const VkPhysicalDeviceProperties&) {
    // Handled inside Rust `resolve_vk_caps` during `init`.
}

void GrVkCaps::initGrCaps(const skgpu::VulkanInterface*,
                          VkPhysicalDevice,
                          const VkPhysicalDeviceProperties&,
                          const VkPhysicalDeviceMemoryProperties&,
                          const VkPhysicalDeviceFeatures2&,
                          const skgpu::VulkanExtensions&) {
    // Handled inside Rust `resolve_vk_caps` during `init`.
}

void GrVkCaps::initShaderCaps(const VkPhysicalDeviceProperties&,
                              const VkPhysicalDeviceFeatures2&) {
    // Handled inside Rust `resolve_vk_caps` during `init`.
}

bool stencil_format_supported(const skgpu::VulkanInterface* interface,
                              VkPhysicalDevice physDev,
                              VkFormat format) {
    VkFormatProperties props;
    memset(&props, 0, sizeof(VkFormatProperties));
    GR_VK_CALL(interface, GetPhysicalDeviceFormatProperties(physDev, format, &props));
    return skia_rs_ganesh_vk_core_stencil_format_features_supported(props.optimalTilingFeatures);
}

void GrVkCaps::initStencilFormat(const skgpu::VulkanInterface* interface,
                                 VkPhysicalDevice physDev) {
    bool s8 = stencil_format_supported(interface, physDev, VK_FORMAT_S8_UINT);
    bool d24s8 = !s8 && stencil_format_supported(interface, physDev, VK_FORMAT_D24_UNORM_S8_UINT);
    if (!s8 && !d24s8) {
        SkASSERT(stencil_format_supported(interface, physDev, VK_FORMAT_D32_SFLOAT_S8_UINT));
    }
    fPreferredStencilFormat =
            static_cast<VkFormat>(skia_rs_ganesh_vk_core_select_preferred_stencil_format(s8, d24s8));
}

void GrVkCaps::setColorType(GrColorType colorType, std::initializer_list<VkFormat> formats) {
    int idx = static_cast<int>(colorType);
    for (VkFormat fmt : formats) {
        const auto& info = this->getFormatInfo(fmt);
        for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
            if (info.fColorTypeInfos[i].fColorType == colorType) {
                fColorTypeToFormatTable[idx] = fmt;
                return;
            }
        }
    }
}

const GrVkCaps::FormatInfo& GrVkCaps::getFormatInfo(VkFormat format) const {
    return const_cast<GrVkCaps*>(this)->getFormatInfo(format);
}

GrVkCaps::FormatInfo& GrVkCaps::getFormatInfo(VkFormat format) {
    int32_t idx = skia_rs_ganesh_vk_core_vk_format_table_index(static_cast<uint32_t>(format));
    if (idx >= 0 && static_cast<size_t>(idx) < kNumVkFormats) {
        return fFormatTable[idx];
    }
    static FormatInfo kInvalidFormat;
    return kInvalidFormat;
}

void GrVkCaps::initFormatTable(const GrContextOptions& contextOptions,
                               const skgpu::VulkanInterface* interface,
                               VkPhysicalDevice physDev,
                               const VkPhysicalDeviceProperties& properties,
                               const VkPhysicalDeviceFeatures2& features,
                               const skgpu::VulkanExtensions& extensions) {
    std::array<uint32_t, kNumVkFormats> vkFormats{};
    size_t count = skia_rs_ganesh_vk_core_get_vk_formats(vkFormats.data(), vkFormats.size());
    SkASSERT(count == kNumVkFormats);

    const auto rgba10x6Feature =
            skgpu::GetExtensionFeatureStruct<VkPhysicalDeviceRGBA10X6FormatsFeaturesEXT>(
                    features, VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT);
    bool supportsRgba10x6 =
            rgba10x6Feature && rgba10x6Feature->formatRgba10x6WithoutYCbCrSampler;

    std::array<bool, kNumVkFormats> texturable{};
    for (size_t i = 0; i < count; ++i) {
        VkFormat fmt = static_cast<VkFormat>(vkFormats[i]);
        auto& info = fFormatTable[i];
        if (skia_rs_ganesh_vk_core_format_should_init(
                    vkFormats[i], fSupportsYcbcrConversion, supportsRgba10x6)) {
            info.init(contextOptions, interface, physDev, properties, fmt);
        }
        bool isTex = SkToBool(info.fOptimalFlags & FormatInfo::kTexturable_Flag);
        texturable[i] = isTex;
        if (isTex) {
            std::array<FfiVkColorTypeInfoSpec, 4> specs{};
            size_t n = skia_rs_ganesh_vk_core_format_color_type_infos(
                    vkFormats[i], specs.data(), specs.size());
            if (n > 0) {
                info.fColorTypeInfoCount = static_cast<int>(n);
                info.fColorTypeInfos = std::make_unique<ColorTypeInfo[]>(n);
                for (size_t j = 0; j < n; ++j) {
                    auto& ctInfo = info.fColorTypeInfos[j];
                    ctInfo.fColorType = static_cast<GrColorType>(specs[j].color_type);
                    ctInfo.fTransferColorType =
                            static_cast<GrColorType>(specs[j].transfer_color_type);
                    ctInfo.fFlags = specs[j].flags;
                    ctInfo.fReadSwizzle = swizzle_from_key(specs[j].read_swizzle_key);
                    ctInfo.fWriteSwizzle = swizzle_from_key(specs[j].write_swizzle_key);
                }
            }
        }
    }

    std::array<uint32_t, kGrColorTypeCnt> ctTable{};
    skia_rs_ganesh_vk_core_build_color_type_to_format_table(
            texturable.data(), texturable.size(), ctTable.data(), ctTable.size());
    for (int i = 0; i < kGrColorTypeCnt; ++i) {
        fColorTypeToFormatTable[i] = static_cast<VkFormat>(ctTable[i]);
    }
}

void GrVkCaps::FormatInfo::InitFormatFlags(VkFormatFeatureFlags vkFlags, uint16_t* flags) {
    *flags = *flags | skia_rs_ganesh_vk_core_init_format_flags(static_cast<uint32_t>(vkFlags));
}

void GrVkCaps::FormatInfo::initSampleCounts(const GrContextOptions& contextOptions,
                                            const skgpu::VulkanInterface* interface,
                                            VkPhysicalDevice physDev,
                                            const VkPhysicalDeviceProperties& physProps,
                                            VkFormat format) {
    VkImageUsageFlags usage = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT |
                              VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;
    VkImageFormatProperties properties;
    VkResult result = GR_VK_CALL(interface,
                                 GetPhysicalDeviceImageFormatProperties(physDev,
                                                                        format,
                                                                        VK_IMAGE_TYPE_2D,
                                                                        VK_IMAGE_TILING_OPTIMAL,
                                                                        usage,
                                                                        0,
                                                                        &properties));
    if (result != VK_SUCCESS) {
        return;
    }
    FfiSampleCountsResult res = skia_rs_ganesh_vk_core_filter_sample_counts(
            static_cast<uint32_t>(properties.sampleCounts),
            physProps.vendorID,
            physProps.deviceID,
            contextOptions.fAllowMSAAOnImagination,
            contextOptions.fAllowMSAAOnNewIntel);
    for (uint32_t i = 0; i < res.len; ++i) {
        fColorSampleCounts.push_back(res.counts[i]);
    }
}

void GrVkCaps::FormatInfo::init(const GrContextOptions& contextOptions,
                                const skgpu::VulkanInterface* interface,
                                VkPhysicalDevice physDev,
                                const VkPhysicalDeviceProperties& properties,
                                VkFormat format) {
    VkFormatProperties props;
    memset(&props, 0, sizeof(VkFormatProperties));
    GR_VK_CALL(interface, GetPhysicalDeviceFormatProperties(physDev, format, &props));
    InitFormatFlags(props.linearTilingFeatures, &fLinearFlags);
    InitFormatFlags(props.optimalTilingFeatures, &fOptimalFlags);
    if (fOptimalFlags & kRenderable_Flag) {
        this->initSampleCounts(contextOptions, interface, physDev, properties, format);
    }
}

static bool backend_format_is_external(const GrBackendFormat& format) {
    const skgpu::VulkanYcbcrConversionInfo* ycbcrInfo =
            GrBackendFormats::GetVkYcbcrConversionInfo(format);
    SkASSERT(ycbcrInfo);
    if (ycbcrInfo->isValid() && ycbcrInfo->hasExternalFormat()) {
#ifdef SK_DEBUG
        VkFormat vkFormat;
        SkAssertResult(GrBackendFormats::AsVkFormat(format, &vkFormat));
        SkASSERT(vkFormat == VK_FORMAT_UNDEFINED);
#endif
        return true;
    }
    return false;
}

bool GrVkCaps::isFormatSRGB(const GrBackendFormat& format) const {
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(format, &vkFormat)) {
        return false;
    }
    if (backend_format_is_external(format)) {
        return false;
    }
    SkASSERT(GrVkFormatIsSupported(vkFormat));
    return skia_rs_ganesh_vk_core_format_is_srgb(static_cast<uint32_t>(vkFormat));
}

bool GrVkCaps::isFormatTexturable(const GrBackendFormat& format, GrTextureType) const {
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(format, &vkFormat)) {
        return false;
    }
    if (backend_format_is_external(format)) {
        return true;
    }
    return this->isVkFormatTexturable(vkFormat);
}

bool GrVkCaps::isVkFormatTexturable(VkFormat format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return SkToBool(FormatInfo::kTexturable_Flag & info.fOptimalFlags);
}

bool GrVkCaps::isFormatAsColorTypeRenderable(GrColorType ct,
                                             const GrBackendFormat& format,
                                             int sampleCount) const {
    if (!this->isFormatRenderable(format, sampleCount)) {
        return false;
    }
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(format, &vkFormat)) {
        return false;
    }
    const auto& info = this->getFormatInfo(vkFormat);
    return SkToBool(info.colorTypeFlags(ct) & ColorTypeInfo::kRenderable_Flag);
}

bool GrVkCaps::isFormatRenderable(const GrBackendFormat& format, int sampleCount) const {
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(format, &vkFormat)) {
        return false;
    }
    return this->isFormatRenderable(vkFormat, sampleCount);
}

bool GrVkCaps::isFormatRenderable(VkFormat format, int sampleCount) const {
    return sampleCount <= this->maxRenderTargetSampleCount(format);
}

int GrVkCaps::getRenderTargetSampleCount(int requestedCount, const GrBackendFormat& format) const {
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(format, &vkFormat)) {
        return 0;
    }
    return this->getRenderTargetSampleCount(requestedCount, vkFormat);
}

int GrVkCaps::getRenderTargetSampleCount(int requestedCount, VkFormat format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return skia_rs_ganesh_vk_core_resolve_rt_sample_count(
            requestedCount, info.fColorSampleCounts.data(), info.fColorSampleCounts.size());
}

int GrVkCaps::maxRenderTargetSampleCount(const GrBackendFormat& format) const {
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(format, &vkFormat)) {
        return 0;
    }
    return this->maxRenderTargetSampleCount(vkFormat);
}

int GrVkCaps::maxRenderTargetSampleCount(VkFormat format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return skia_rs_ganesh_vk_core_max_rt_sample_count(
            info.fColorSampleCounts.data(), info.fColorSampleCounts.size());
}

GrCaps::SupportedWrite GrVkCaps::supportedWritePixelsColorType(
        GrColorType surfaceColorType,
        const GrBackendFormat& surfaceFormat,
        GrColorType /*srcColorType*/) const {
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(surfaceFormat, &vkFormat)) {
        return {GrColorType::kUnknown, 0};
    }
    FfiSupportedTransferColorType res =
            skia_rs_ganesh_vk_core_supported_write_pixels_color_type(
                    static_cast<uint32_t>(surfaceColorType),
                    static_cast<uint32_t>(vkFormat),
                    backend_format_is_external(surfaceFormat),
                    this->isVkFormatTexturable(vkFormat));
    return {static_cast<GrColorType>(res.color_type), res.offset_alignment};
}

GrCaps::SurfaceReadPixelsSupport GrVkCaps::surfaceSupportsReadPixels(
        const GrSurface* surface) const {
    auto tex = static_cast<const GrVkTexture*>(surface->asTexture());
    auto texImage = tex ? tex->textureImage() : nullptr;
    auto rt = surface->asRenderTarget();
    uint32_t res = skia_rs_ganesh_vk_core_surface_supports_read_pixels(
            surface->isProtected(),
            tex != nullptr,
            texImage != nullptr,
            texImage ? texImage->ycbcrConversionInfo().isValid() : false,
            texImage ? static_cast<uint32_t>(texImage->imageFormat()) : 0u,
            rt != nullptr,
            rt ? rt->numSamples() : 0);
    return static_cast<SurfaceReadPixelsSupport>(res);
}

GrColorType GrVkCaps::transferColorType(VkFormat vkFormat, GrColorType surfaceColorType) const {
    const auto& info = this->getFormatInfo(vkFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == surfaceColorType) {
            return info.fColorTypeInfos[i].fTransferColorType;
        }
    }
    return GrColorType::kUnknown;
}

bool GrVkCaps::onSurfaceSupportsWritePixels(const GrSurface* surface) const {
    auto rt = surface->asRenderTarget();
    auto tex = static_cast<const GrVkTexture*>(surface->asTexture());
    auto texImage = tex ? tex->textureImage() : nullptr;
    return skia_rs_ganesh_vk_core_surface_supports_write_pixels(
            rt != nullptr,
            rt ? rt->numSamples() : 0,
            tex != nullptr,
            texImage != nullptr,
            texImage ? texImage->ycbcrConversionInfo().isValid() : false);
}

bool GrVkCaps::onAreColorTypeAndFormatCompatible(GrColorType ct,
                                                 const GrBackendFormat& format) const {
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(format, &vkFormat)) {
        return false;
    }
    const skgpu::VulkanYcbcrConversionInfo* ycbcrInfo =
            GrBackendFormats::GetVkYcbcrConversionInfo(format);
    SkASSERT(ycbcrInfo);
    return skia_rs_ganesh_vk_core_are_color_type_and_format_compatible(
            static_cast<uint32_t>(ct),
            static_cast<uint32_t>(vkFormat),
            ycbcrInfo->isValid(),
            ycbcrInfo->hasExternalFormat(),
            this->isVkFormatTexturable(vkFormat));
}

GrBackendFormat GrVkCaps::onGetDefaultBackendFormat(GrColorType ct) const {
    VkFormat format = this->getFormatFromColorType(ct);
    if (format == VK_FORMAT_UNDEFINED) {
        return {};
    }
    return GrBackendFormats::MakeVk(format);
}

bool GrVkCaps::onSupportsDynamicMSAA(const GrRenderTargetProxy* rtProxy) const {
    return skia_rs_ganesh_vk_core_supports_dynamic_msaa(
            this->supportsDiscardableMSAAForDMSAA(),
            rtProxy->supportsVkInputAttachment(),
            rtProxy->numSamples());
}

size_t GrVkCaps::maxStencilBytesPerBlock() const {
    return skgpu::VkFormatBytesPerBlock(fPreferredStencilFormat);
}

bool GrVkCaps::renderTargetSupportsDiscardableMSAA(const GrVkRenderTarget* rt) const {
    auto resolve = rt->resolveAttachment();
    return skia_rs_ganesh_vk_core_rt_supports_discardable_msaa(
            resolve != nullptr,
            resolve ? resolve->supportsInputAttachmentUsage() : false,
            rt->numSamples(),
            this->preferDiscardableMSAAAttachment(),
            this->supportsDiscardableMSAAForDMSAA());
}

bool GrVkCaps::programInfoWillUseDiscardableMSAA(const GrProgramInfo& programInfo) const {
    return skia_rs_ganesh_vk_core_program_info_uses_discardable_msaa(
            programInfo.targetHasVkResolveAttachmentWithInput(),
            programInfo.numSamples(),
            programInfo.targetsNumSamples(),
            this->preferDiscardableMSAAAttachment(),
            this->supportsDiscardableMSAAForDMSAA());
}

GrBackendFormat GrVkCaps::getBackendFormatFromCompressionType(
        SkTextureCompressionType compressionType) const {
    VkFormat fmt = static_cast<VkFormat>(skia_rs_ganesh_vk_core_compression_type_to_vk_format(
            static_cast<uint32_t>(compressionType),
            this->isVkFormatTexturable(VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK),
            this->isVkFormatTexturable(VK_FORMAT_BC1_RGB_UNORM_BLOCK),
            this->isVkFormatTexturable(VK_FORMAT_BC1_RGBA_UNORM_BLOCK)));
    if (fmt == VK_FORMAT_UNDEFINED) {
        return {};
    }
    return GrBackendFormats::MakeVk(fmt);
}

skgpu::Swizzle GrVkCaps::onGetReadSwizzle(const GrBackendFormat& format,
                                          GrColorType colorType) const {
    VkFormat vkFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &vkFormat));
    const skgpu::VulkanYcbcrConversionInfo* ycbcrInfo =
            GrBackendFormats::GetVkYcbcrConversionInfo(format);
    SkASSERT(ycbcrInfo);
    if (ycbcrInfo->isValid() && ycbcrInfo->hasExternalFormat()) {
        return skgpu::Swizzle{"rgba"};
    }
    const auto& info = this->getFormatInfo(vkFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        const auto& ctInfo = info.fColorTypeInfos[i];
        if (ctInfo.fColorType == colorType) {
            return ctInfo.fReadSwizzle;
        }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.",
                 static_cast<int>(colorType),
                 static_cast<int>(vkFormat));
    return {};
}

skgpu::Swizzle GrVkCaps::getWriteSwizzle(const GrBackendFormat& format,
                                         GrColorType colorType) const {
    VkFormat vkFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &vkFormat));
    const auto& info = this->getFormatInfo(vkFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        const auto& ctInfo = info.fColorTypeInfos[i];
        if (ctInfo.fColorType == colorType) {
            return ctInfo.fWriteSwizzle;
        }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.",
                 static_cast<int>(colorType),
                 static_cast<int>(vkFormat));
    return {};
}

GrDstSampleFlags GrVkCaps::onGetDstSampleFlagsForProxy(const GrRenderTargetProxy* rt) const {
    return static_cast<GrDstSampleFlags>(skia_rs_ganesh_vk_core_dst_sample_flags_for_proxy(
            rt->numSamples(), SkToBool(rt->asTextureProxy()), rt->supportsVkInputAttachment()));
}

uint64_t GrVkCaps::computeFormatKey(const GrBackendFormat& format) const {
    VkFormat vkFormat;
    SkAssertResult(GrBackendFormats::AsVkFormat(format, &vkFormat));
#ifdef SK_DEBUG
    const skgpu::VulkanYcbcrConversionInfo* ycbcrInfo =
            GrBackendFormats::GetVkYcbcrConversionInfo(format);
    SkASSERT(ycbcrInfo);
    SkASSERT(!ycbcrInfo->isValid() || !ycbcrInfo->hasExternalFormat());
#endif
    return static_cast<uint64_t>(vkFormat);
}

GrCaps::SupportedRead GrVkCaps::onSupportedReadPixelsColorType(
        GrColorType srcColorType,
        const GrBackendFormat& srcBackendFormat,
        GrColorType /*dstColorType*/) const {
    VkFormat vkFormat;
    if (!GrBackendFormats::AsVkFormat(srcBackendFormat, &vkFormat)) {
        return {GrColorType::kUnknown, 0};
    }
    SkTextureCompressionType compression = GrBackendFormatToCompressionType(srcBackendFormat);
    FfiSupportedTransferColorType res =
            skia_rs_ganesh_vk_core_supported_read_pixels_color_type(
                    static_cast<uint32_t>(srcColorType),
                    static_cast<uint32_t>(vkFormat),
                    static_cast<uint32_t>(compression),
                    this->isVkFormatTexturable(vkFormat));
    return {static_cast<GrColorType>(res.color_type), res.offset_alignment};
}

int GrVkCaps::getFragmentUniformBinding() const {
    return skia_rs_ganesh_vk_core_fragment_uniform_binding();
}

int GrVkCaps::getFragmentUniformSet() const {
    return skia_rs_ganesh_vk_core_fragment_uniform_set();
}

void GrVkCaps::addExtraSamplerKey(skgpu::KeyBuilder* b,
                                  GrSamplerState samplerState,
                                  const GrBackendFormat& format) const {
    const skgpu::VulkanYcbcrConversionInfo* ycbcrInfo =
            GrBackendFormats::GetVkYcbcrConversionInfo(format);
    if (!ycbcrInfo) {
        return;
    }

    GrVkSampler::Key key = GrVkSampler::GenerateKey(samplerState, *ycbcrInfo);

    constexpr size_t numInts = (sizeof(key) + 3) / 4;
    uint32_t tmp[numInts];
    memcpy(tmp, &key, sizeof(key));

    for (size_t i = 0; i < numInts; ++i) {
        b->add32(tmp[i]);
    }
}

GrProgramDesc GrVkCaps::makeDesc(GrRenderTarget* rt,
                                 const GrProgramInfo& programInfo,
                                 ProgramDescOverrideFlags overrideFlags) const {
    GrProgramDesc desc;
    GrProgramDesc::Build(&desc, programInfo, *this);

    skgpu::KeyBuilder b(desc.key());
    b.add32(GrVkGpu::kShader_PersistentCacheKeyType);

    FfiProgramDescRenderPassPlan plan = skia_rs_ganesh_vk_core_plan_program_desc_rp(
            static_cast<uint32_t>(programInfo.renderPassBarriers()),
            programInfo.targetHasVkResolveAttachmentWithInput(),
            programInfo.numSamples(),
            programInfo.targetsNumSamples(),
            static_cast<uint32_t>(programInfo.colorLoadOp()),
            static_cast<uint32_t>(overrideFlags),
            this->preferDiscardableMSAAAttachment(),
            this->supportsDiscardableMSAAForDMSAA());

    auto selfDepFlags = static_cast<GrVkRenderPass::SelfDependencyFlags>(plan.self_dep_flags);
    bool needsResolve = plan.needs_resolve;
    auto loadFromResolve = static_cast<GrVkRenderPass::LoadFromResolve>(plan.load_from_resolve);

    SkASSERT(!(overrideFlags & GrCaps::ProgramDescOverrideFlags::kVulkanHasResolveLoadSubpass) ||
             needsResolve);

    if (rt) {
        GrVkRenderTarget* vkRT = static_cast<GrVkRenderTarget*>(rt);
        SkASSERT(!needsResolve || (vkRT->resolveAttachment() &&
                                   vkRT->resolveAttachment()->supportsInputAttachmentUsage()));

        bool needsStencil = programInfo.needsStencil() || programInfo.isStencilEnabled();
        auto rp = vkRT->getSimpleRenderPass(needsResolve, needsStencil, selfDepFlags,
                                            loadFromResolve);
        SkASSERT(rp);
        rp->genKey(&b);

#ifdef SK_DEBUG
        if (!rp->isExternal()) {
            GrVkRenderPass::AttachmentsDescriptor attachmentsDescriptor;
            GrVkRenderPass::AttachmentFlags attachmentFlags;
            GrVkRenderTarget::ReconstructAttachmentsDescriptor(*this, programInfo,
                                                               &attachmentsDescriptor,
                                                               &attachmentFlags);
            SkASSERT(rp->isCompatible(attachmentsDescriptor, attachmentFlags, selfDepFlags,
                                      loadFromResolve));
        }
#endif
    } else {
        GrVkRenderPass::AttachmentsDescriptor attachmentsDescriptor;
        GrVkRenderPass::AttachmentFlags attachmentFlags;
        GrVkRenderTarget::ReconstructAttachmentsDescriptor(*this, programInfo,
                                                           &attachmentsDescriptor,
                                                           &attachmentFlags);

        GrVkRenderPass::GenKey(&b, attachmentFlags, attachmentsDescriptor, selfDepFlags,
                               loadFromResolve, 0);
    }

    GrStencilSettings stencil = programInfo.nonGLStencilSettings();
    stencil.genKey(&b, true);

    programInfo.pipeline().genKey(&b, *this);
    b.add32(programInfo.numSamples());
    b.add32(programInfo.primitiveTypeKey());
    b.flush();
    return desc;
}

GrInternalSurfaceFlags GrVkCaps::getExtraSurfaceFlagsForDeferredRT() const {
    return GrInternalSurfaceFlags::kVkRTSupportsInputAttachment;
}

VkShaderStageFlags GrVkCaps::getPushConstantStageFlags() const {
    return static_cast<VkShaderStageFlags>(skia_rs_ganesh_vk_core_push_constant_stage_flags());
}

GrVkCaps::IntelGPUType GrVkCaps::GetIntelGPUType(uint32_t deviceID) {
    return static_cast<IntelGPUType>(skia_rs_ganesh_vk_core_get_intel_gpu_type(deviceID));
}

#if defined(GPU_TEST_UTILS)
std::vector<GrTest::TestFormatColorTypeCombination> GrVkCaps::getTestingCombinations() const {
    std::array<FfiTestingCombination, 32> raw{};
    size_t n = skia_rs_ganesh_vk_core_testing_combinations(raw.data(), raw.size());
    std::vector<GrTest::TestFormatColorTypeCombination> combos;
    combos.reserve(n);
    for (size_t i = 0; i < n; ++i) {
        combos.push_back({static_cast<GrColorType>(raw[i].color_type),
                          GrBackendFormats::MakeVk(static_cast<VkFormat>(raw[i].vk_format))});
    }
    return combos;
}
#endif
